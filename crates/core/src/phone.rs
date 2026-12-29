//! Windows 11 Phone Link companion state parsed from `StartMenuCompanion.json`.
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Phone {
    pub name: String,
    pub connected: bool,
    pub bluetooth: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub open_url: String,
    pub screen_url: String,
    pub actions: Vec<PhoneAction>,
    pub recent: Vec<PhoneRecent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneAction {
    pub kind: ActionKind,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Messages,
    Calls,
    Photos,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneRecent {
    pub title: String,
    pub time: String,
    pub sub: String,
    pub url: String,
}

fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn is_connected_text(lower: &str) -> bool {
    lower.contains("connected") && !lower.contains("disconnected") && !lower.contains("not connected") && !lower.contains("offline")
}

fn parse_percent(s: &str) -> Option<u8> {
    let pct = s.find('%')?;
    let digits_rev: String = s[..pct].chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    if digits_rev.is_empty() {
        return None;
    }
    let num: String = digits_rev.chars().rev().collect();
    num.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn exact_percent(s: &str) -> Option<u8> {
    let t = s.trim();
    let num = t.strip_suffix('%')?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    num.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn collect_texts(node: &Value, out: &mut Vec<String>) {
    if str_at(node, "type") == "TextBlock" {
        let t = str_at(node, "text").trim();
        if !t.is_empty() {
            out.push(t.to_string());
        }
    }
    for key in ["items", "columns", "actions"] {
        if let Some(arr) = node.get(key).and_then(Value::as_array) {
            for child in arr {
                collect_texts(child, out);
            }
        }
    }
}

fn set_action(actions: &mut Vec<PhoneAction>, kind: ActionKind, url: &str) {
    if let Some(existing) = actions.iter_mut().find(|a| a.kind == kind) {
        if existing.url.is_empty() {
            existing.url = url.to_string();
        }
    } else {
        actions.push(PhoneAction { kind, url: url.to_string() });
    }
}

fn split_detail(raw_title: &str, fallback: Option<&str>) -> (String, String) {
    if let Some((_, rest)) = raw_title.split_once(". ") {
        let rest = rest.trim();
        if let Some((when, body)) = rest.split_once(". ") {
            let trimmed = when.trim();
            let clean = if trimmed.len() >= 12 && trimmed[..12].eq_ignore_ascii_case("most recent ") { trimmed[12..].trim() } else { trimmed };
            if !clean.is_empty() && clean.chars().count() <= 36 {
                return (clean.to_string(), body.trim().replace(". ", " · "));
            }
        }
        return (String::new(), rest.replace(". ", " · "));
    }
    (String::new(), fallback.unwrap_or("").trim().to_string())
}

fn walk(node: &Value, out: &mut Phone) {
    let tip = str_at(node, "tooltip");
    if !tip.is_empty() {
        let lower = tip.to_lowercase();
        if is_connected_text(&lower) {
            out.connected = true;
        }
        if lower.contains("bluetooth") && (lower.contains("turned on") || lower.contains("connected") || lower.contains(" on")) && !lower.contains("off") {
            out.bluetooth = true;
        }
        if lower.contains("charging") {
            out.charging = true;
        }
        if out.battery.is_none() && (lower.contains("battery") || lower.contains("pin")) {
            out.battery = parse_percent(tip);
        }
    }

    if str_at(node, "type") == "TextBlock" && out.battery.is_none() {
        if let Some(b) = exact_percent(str_at(node, "text")) {
            out.battery = Some(b);
        }
    }

    if let Some(act) = node.get("selectAction") {
        let url = str_at(act, "url");
        if url.starts_with("ms-phone:") {
            if url.starts_with("ms-phone:messages") {
                set_action(&mut out.actions, ActionKind::Messages, url);
                return;
            } else if url.starts_with("ms-phone:calling") {
                set_action(&mut out.actions, ActionKind::Calls, url);
                return;
            } else if url.starts_with("ms-phone:photos") {
                set_action(&mut out.actions, ActionKind::Photos, url);
                return;
            } else if url.starts_with("ms-phone:filetransfer") {
                set_action(&mut out.actions, ActionKind::Files, url);
                return;
            } else if !url.starts_with("ms-phone:settings") {
                let mut texts = Vec::new();
                collect_texts(node, &mut texts);
                if texts.is_empty() {
                    if url.starts_with("ms-phone:remoting") && out.screen_url.is_empty() {
                        out.screen_url = url.to_string();
                    }
                } else if out.recent.len() < 8 {
                    let title = texts[0].clone();
                    let raw_title = str_at(act, "title");
                    let (time, sub) = split_detail(raw_title, texts.get(1).map(String::as_str));
                    if !out.recent.iter().any(|r| r.title == title && r.sub == sub) {
                        out.recent.push(PhoneRecent { title, time, sub, url: url.to_string() });
                    }
                    return;
                }
            }
        }
    }

    for key in ["items", "columns", "actions"] {
        if let Some(arr) = node.get(key).and_then(Value::as_array) {
            for child in arr {
                walk(child, out);
            }
        }
    }
}

pub fn parse(json: &str) -> Option<Phone> {
    let v: Value = serde_json::from_str(json).ok()?;
    let body = v.get("body").and_then(Value::as_array)?;
    let speak = str_at(&v, "speak");

    let mut phone = Phone::default();

    phone.name = body
        .iter()
        .find(|n| str_at(n, "type") == "TextBlock" && str_at(n, "weight").eq_ignore_ascii_case("Bolder"))
        .map(|n| str_at(n, "text").trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| speak.split_once(" - ").map(|(name, _)| name.trim().to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_default();
    if phone.name.is_empty() {
        return None;
    }

    if is_connected_text(&speak.to_lowercase()) {
        phone.connected = true;
    }

    if let Some(comp) = v.get("companionActions").and_then(Value::as_array) {
        for act in comp {
            let url = str_at(act, "url");
            if url.starts_with("ms-phone:remoting") && phone.screen_url.is_empty() {
                phone.screen_url = url.to_string();
            } else if url.starts_with("ms-phone:") && !url.starts_with("ms-phone:remoting") && !url.starts_with("ms-phone:settings") && phone.open_url.is_empty() {
                phone.open_url = url.to_string();
            }
        }
    }

    for node in body {
        walk(node, &mut phone);
    }

    if phone.open_url.is_empty() {
        phone.open_url = "ms-phone:".into();
    }

    let ordered = [(ActionKind::Messages, "ms-phone:messages"), (ActionKind::Calls, "ms-phone:calling"), (ActionKind::Photos, "ms-phone:photos"), (ActionKind::Files, "ms-phone:filetransfer")];
    let parsed_actions = std::mem::take(&mut phone.actions);
    phone.actions = ordered
        .into_iter()
        .map(|(kind, fallback)| {
            let url = parsed_actions.iter().find(|a| a.kind == kind && !a.url.is_empty()).map_or_else(|| fallback.to_string(), |a| a.url.clone());
            PhoneAction { kind, url }
        })
        .collect();

    Some(phone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_companion_json_fixture() {
        let json = r#"{
            "speak": "S21 FE - Connected to your PC",
            "companionActions": [
                { "title": "Open Phone Link", "url": "ms-phone:?ref=StartMenu" },
                { "title": "Open phone screen", "url": "ms-phone:remoting?ref=StartMenu" },
                { "title": "Settings", "url": "ms-phone:settings?ref=StartMenu" }
            ],
            "body": [
                { "type": "TextBlock", "text": "S21 FE", "weight": "Bolder" },
                {
                    "type": "ColumnSet",
                    "columns": [
                        { "items": [{ "type": "Image", "tooltip": "Connected to your PC" }] },
                        { "items": [{ "type": "Image", "tooltip": "Bluetooth on your mobile device is turned on" }] },
                        { "items": [{ "type": "Image", "tooltip": "Battery 96% remaining" }] },
                        { "items": [{ "type": "TextBlock", "text": "96%" }] }
                    ]
                },
                {
                    "type": "Container",
                    "items": [
                        { "type": "ColumnSet", "selectAction": { "url": "ms-phone:messages?cid=1" }, "columns": [{ "items": [{ "type": "TextBlock", "text": "Messages" }] }] },
                        { "type": "ColumnSet", "selectAction": { "url": "ms-phone:calling?cid=1" }, "columns": [{ "items": [{ "type": "TextBlock", "text": "Calls" }] }] },
                        { "type": "ColumnSet", "selectAction": { "url": "ms-phone:photos?cid=1" }, "columns": [{ "items": [{ "type": "TextBlock", "text": "Photos" }] }] },
                        { "type": "ColumnSet", "selectAction": { "url": "ms-phone:filetransfer?cid=1" }, "columns": [{ "items": [{ "type": "TextBlock", "text": "Send files" }] }] }
                    ]
                },
                {
                    "type": "Container",
                    "items": [
                        {
                            "type": "ColumnSet",
                            "selectAction": { "url": "ms-phone:remoting?n=1", "title": "1 new notification from Google. 12 minutes ago. 17° Cloudy" },
                            "columns": [{ "items": [{ "type": "TextBlock", "text": "Google" }, { "type": "TextBlock", "text": "1 new notification" }] }]
                        },
                        {
                            "type": "ColumnSet",
                            "selectAction": { "url": "ms-phone:remoting?n=1", "title": "1 new notification from Google. 12 minutes ago. 17° Cloudy" },
                            "columns": [{ "items": [{ "type": "TextBlock", "text": "Google" }, { "type": "TextBlock", "text": "1 new notification" }] }]
                        }
                    ]
                }
            ]
        }"#;
        let p = parse(json).unwrap();
        assert_eq!(p.name, "S21 FE");
        assert!(p.connected);
        assert!(p.bluetooth);
        assert_eq!(p.battery, Some(96));
        assert!(!p.charging);
        assert_eq!(p.open_url, "ms-phone:?ref=StartMenu");
        assert_eq!(p.screen_url, "ms-phone:remoting?ref=StartMenu");
        assert_eq!(p.actions.len(), 4);
        assert_eq!(p.actions[0].url, "ms-phone:messages?cid=1");
        assert_eq!(p.actions[3].url, "ms-phone:filetransfer?cid=1");
        assert_eq!(p.recent.len(), 1);
        assert_eq!(p.recent[0].title, "Google");
        assert_eq!(p.recent[0].time, "12 minutes ago");
        assert_eq!(p.recent[0].sub, "17° Cloudy");
    }

    #[test]
    fn splits_most_recent_prefix_and_long_body() {
        let (time, body) = split_detail("1 new notification from Messenger. Most recent 33 seconds ago. Group chat: Hello everyone. Are you free tonight?", None);
        assert_eq!(time, "33 seconds ago");
        assert_eq!(body, "Group chat: Hello everyone · Are you free tonight?");
        let (time2, body2) = split_detail("Fallback title without separator", Some("1 new notification"));
        assert_eq!((time2.as_str(), body2.as_str()), ("", "1 new notification"));
    }

    #[test]
    fn handles_disconnected_charging_and_fallbacks() {
        let json = r#"{
            "speak": "Pixel 9 - Disconnected",
            "body": [
                { "type": "Image", "tooltip": "Battery 42% charging" }
            ]
        }"#;
        let p = parse(json).unwrap();
        assert_eq!(p.name, "Pixel 9");
        assert!(!p.connected);
        assert!(!p.bluetooth);
        assert_eq!(p.battery, Some(42));
        assert!(p.charging);
        assert_eq!(p.open_url, "ms-phone:");
        assert!(p.screen_url.is_empty());
        assert_eq!(p.actions.len(), 4);
        assert_eq!(p.actions[0].url, "ms-phone:messages");
        assert!(p.recent.is_empty());
    }

    #[test]
    fn rejects_invalid_or_empty_json() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"body":[]}"#), None);
    }
}
