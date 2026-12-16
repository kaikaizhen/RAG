//! 將答案切成完整文字元素並格式化為 SSE 事件。
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_EVENTS: usize = 120;
pub const DELAY_MILLISECONDS: u64 = 12;

pub fn chunks(text: &str, max_events: usize) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let elements: Vec<&str> = normalized.graphemes(true).collect();
    let per_chunk = elements.len().div_ceil(max_events.max(1)).max(1);
    elements.chunks(per_chunk).map(|chunk| chunk.concat()).collect()
}

pub fn format_data(chunk: &str) -> String {
    let mut event = String::new();
    for line in chunk.split('\n') {
        event.push_str("data: ");
        event.push_str(line);
        event.push('\n');
    }
    event.push('\n');
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_preserve_graphemes_and_bound_the_event_count() {
        let answer = "👍🏽👨‍👩‍👧‍👦é".repeat(80);
        let parts = chunks(&answer, 7);
        assert!(parts.len() <= 7);
        assert_eq!(parts.concat(), answer);
        let expected: Vec<_> = answer.graphemes(true).collect();
        let actual: Vec<String> = parts.iter().flat_map(|s| s.graphemes(true).map(str::to_owned)).collect();
        assert_eq!(actual.iter().map(String::as_str).collect::<Vec<_>>(), expected);
    }
    #[test]
    fn events_preserve_newlines_and_whitespace() {
        let answer = "第一行\n\n第三行  \r\n👍🏽\r最後一行\n";
        let parts = chunks(answer, 7);
        assert_eq!(parts.concat(), answer.replace("\r\n", "\n").replace('\r', "\n"));
        for part in parts {
            let event = format_data(&part);
            assert!(event.ends_with("\n\n"));
            let decoded = event.strip_suffix("\n\n").unwrap().split('\n').map(|line| line.strip_prefix("data: ").unwrap()).collect::<Vec<_>>().join("\n");
            assert_eq!(decoded, part);
        }
        assert!(chunks("", 0).is_empty());
    }
}
