//! 解析筆記內文中的雙括號引用，略過程式碼。
use std::collections::HashSet;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference { Id(i32), Title(String) }
const MAX_REFERENCES: usize = 100;

pub fn parse(content: &str) -> Vec<Reference> {
    let text = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut visible = String::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
        let trimmed = line.trim_start_matches([' ', '\t']);
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        let length = marker.map_or(0, |c| trimmed.chars().take_while(|v| *v == c).count());
        if let Some((kind, count)) = fence {
            if indent <= 3 && marker == Some(kind) && length >= count && trimmed[length..].trim().is_empty() { fence = None; }
            visible.push('\n'); continue;
        }
        if indent <= 3 && length >= 3 { fence = Some((marker.unwrap(), length)); visible.push('\n'); continue; }
        visible.push_str(line);
    }
    let chars: Vec<char> = visible.chars().collect();
    let mut i = 0; let mut refs = Vec::new(); let mut seen = HashSet::new();
    while i < chars.len() {
        if chars[i] == '`' {
            let mut end = i; while end < chars.len() && chars[end] == '`' { end += 1; }
            let count = end - i; let mut cursor = end; let mut close = None;
            while cursor < chars.len() {
                if chars[cursor] == '`' { let start = cursor; while cursor < chars.len() && chars[cursor] == '`' { cursor += 1; } if cursor - start == count && start > end { close = Some(cursor); break; } }
                else { cursor += 1; }
            }
            if let Some(close) = close { i = close; continue; }
            i = end; continue;
        }
        if chars[i] != '[' || chars.get(i + 1) != Some(&'[') { i += 1; continue; }
        let start = i + 2; let mut end = start;
        while end + 1 < chars.len() && !(chars[end] == ']' && chars[end + 1] == ']') && chars[end] != '\n' { end += 1; }
        if end + 1 >= chars.len() || chars[end] != ']' || chars[end + 1] != ']' { i += 1; continue; }
        let raw: String = chars[start..end].iter().collect();
        let (target, label) = raw.split_once('|').map_or((raw.as_str(), None), |(target, label)| (target, Some(label)));
        if target.is_empty() || target.encode_utf16().count() > 200 || target.contains(['[', ']']) || label.is_some_and(|v| v.encode_utf16().count() > 200 || v.contains(['[', ']'])) { i = end + 2; continue; }
        let target = target.trim();
        let reference = if let Some(id) = target.strip_prefix('#') { id.trim().parse::<i32>().ok().filter(|id| *id > 0).map(Reference::Id) }
            else if !target.is_empty() { Some(Reference::Title(target.into())) } else { None };
        if let Some(reference) = reference {
            let key = match &reference { Reference::Id(id) => format!("#{id}"), Reference::Title(title) => title.to_lowercase() };
            if seen.insert(key) { refs.push(reference); if refs.len() == MAX_REFERENCES { break; } }
        }
        i = end + 2;
    }
    refs
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_ignore_code_and_deduplicate_titles_and_ids() {
        let input = "[[#3|三]] [[ 標題 ]] [[標題|別名]] `[[#9]]`\n~~~\n[[#8]]\n~~~\n[[#0]] [[#abc]] [[]] [[a|b|c]]";
        assert_eq!(parse(input), vec![Reference::Id(3), Reference::Title("標題".into()), Reference::Title("a".into())]);
        assert!(parse("沒有任何引用 [單括號] [[未結束").is_empty());
    }
    #[test]
    fn long_fences_and_inline_ticks_are_kept_out_of_results() {
        assert_eq!(parse("````text\n[[hidden]]\n```\n[[also hidden]]\n````\n``code [[hidden]]`` [[visible]]"), vec![Reference::Title("visible".into())]);
        assert_eq!(parse(&(1..=101).map(|i| format!("[[#{i}]] ")).collect::<String>()).len(), 100);
    }
}
