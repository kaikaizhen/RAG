//! 筆記資料夾的樹狀限制。
use std::collections::{HashMap, HashSet, VecDeque};
use lib_app::lib_http::{HttpError, StatusCode};

pub const MAX_DEPTH: usize = 8;
pub const MAX_FOLDERS: usize = 500;
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Folder { pub id: i32, pub parent_id: Option<i32>, pub name: String }
fn error(status: StatusCode, message: impl Into<String>) -> HttpError { HttpError::new(status, message) }
fn normalize(raw: &str) -> Result<String, HttpError> {
    let name = raw.trim();
    if name.is_empty() { return Err(error(StatusCode::BAD_REQUEST, "資料夾名稱必填")); }
    if name.encode_utf16().count() > 100 || name.contains('/') || name.chars().any(char::is_control) { return Err(error(StatusCode::BAD_REQUEST, "資料夾名稱最長 100 字，且不可含斜線或控制字元")); }
    Ok(name.into())
}
fn same_name(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }
pub fn subtree(folders: &[Folder], root: i32) -> HashSet<i32> {
    let mut seen = HashSet::from([root]); let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        for child in folders.iter().filter(|f| f.parent_id == Some(id)) { if seen.insert(child.id) { queue.push_back(child.id); } }
    }
    seen
}
fn depth(folders: &[Folder], parent: Option<i32>) -> usize {
    let mut depth = 0; let mut cursor = parent;
    while let Some(id) = cursor { if depth > MAX_DEPTH + 1 { break; } depth += 1; cursor = folders.iter().find(|f| f.id == id).and_then(|f| f.parent_id); }
    depth
}
fn height(folders: &[Folder], id: i32, guard: usize) -> usize {
    if guard > MAX_DEPTH + 2 { return 0; }
    1 + folders.iter().filter(|f| f.parent_id == Some(id)).map(|f| height(folders, f.id, guard + 1)).max().unwrap_or(0)
}
fn sibling(folders: &[Folder], parent: Option<i32>, name: &str, ignore: Option<i32>) -> bool {
    folders.iter().any(|f| Some(f.id) != ignore && f.parent_id == parent && same_name(&f.name, name))
}
pub fn validate_create(folders: &[Folder], name: &str, parent: Option<i32>) -> Result<String, HttpError> {
    let name = normalize(name)?;
    if parent.is_some_and(|id| !folders.iter().any(|f| f.id == id)) { return Err(error(StatusCode::NOT_FOUND, "查無上層資料夾")); }
    if depth(folders, parent) + 1 > MAX_DEPTH { return Err(error(StatusCode::BAD_REQUEST, "資料夾最多 8 層")); }
    if folders.len() >= MAX_FOLDERS { return Err(error(StatusCode::TOO_MANY_REQUESTS, "這個空間最多 500 個資料夾")); }
    if sibling(folders, parent, &name, None) { return Err(error(StatusCode::CONFLICT, "這個位置已經有同名的資料夾")); }
    Ok(name)
}
pub fn validate_move(folders: &[Folder], id: i32, name: &str, parent: Option<i32>) -> Result<String, HttpError> {
    if !folders.iter().any(|f| f.id == id) { return Err(error(StatusCode::NOT_FOUND, "查無此資料夾")); }
    let name = normalize(name)?;
    if let Some(p) = parent {
        if !folders.iter().any(|f| f.id == p) { return Err(error(StatusCode::NOT_FOUND, "查無上層資料夾")); }
        if subtree(folders, id).contains(&p) { return Err(error(StatusCode::BAD_REQUEST, "不能把資料夾搬進它自己或它的子資料夾底下")); }
    }
    if depth(folders, parent) + height(folders, id, 0) > MAX_DEPTH { return Err(error(StatusCode::BAD_REQUEST, "資料夾最多 8 層")); }
    if sibling(folders, parent, &name, Some(id)) { return Err(error(StatusCode::CONFLICT, "這個位置已經有同名的資料夾")); }
    Ok(name)
}
pub fn validate_delete(folders: &[Folder], id: i32) -> Result<Option<i32>, HttpError> {
    let folder = folders.iter().find(|f| f.id == id).ok_or_else(|| error(StatusCode::NOT_FOUND, "查無此資料夾"))?;
    for child in folders.iter().filter(|f| f.parent_id == Some(id)) {
        if sibling(folders, folder.parent_id, &child.name, Some(id)) { return Err(error(StatusCode::CONFLICT, format!("上一層已經有名為「{}」的資料夾，請先改名再刪除", child.name))); }
    }
    Ok(folder.parent_id)
}
pub fn paths(folders: &[Folder]) -> HashMap<i32, String> {
    let mut result = HashMap::new();
    for folder in folders {
        let mut names = Vec::new(); let mut cursor = Some(folder.id);
        while let Some(id) = cursor { if names.len() > MAX_DEPTH { break; } let Some(item) = folders.iter().find(|f| f.id == id) else { break }; names.push(item.name.clone()); cursor = item.parent_id; }
        names.reverse(); result.insert(folder.id, names.join(" / "));
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    fn f(id: i32, parent_id: Option<i32>, name: &str) -> Folder { Folder { id, parent_id, name: name.into() } }
    #[test]
    fn moving_a_folder_cannot_create_a_cycle_or_exceed_the_depth_limit() {
        let folders = vec![f(1,None,"A"), f(2,Some(1),"B"), f(3,Some(2),"C"), f(4,None,"X")];
        assert_eq!(validate_move(&folders, 1, "A", Some(3)).unwrap_err().status, StatusCode::BAD_REQUEST);
        assert_eq!(paths(&folders)[&3], "A / B / C");
        assert_eq!(subtree(&folders, 1), HashSet::from([1,2,3]));
        let chain: Vec<_> = (1..=8).map(|id| f(id, (id > 1).then_some(id-1), "x")).collect();
        assert!(validate_create(&chain, "ninth", Some(8)).is_err());
    }
    #[test]
    fn names_are_unique_among_siblings_and_delete_checks_children() {
        let folders = vec![f(1,None,"A"), f(2,Some(1),"Docs"), f(3,None,"docs")];
        assert_eq!(validate_create(&folders, " DOCS ", None).unwrap_err().status, StatusCode::CONFLICT);
        assert_eq!(validate_delete(&folders, 1).unwrap_err().status, StatusCode::CONFLICT);
        assert!(validate_create(&folders, "a/b", None).is_err());
        assert_eq!(validate_move(&folders, 2, "Renamed", Some(1)).unwrap(), "Renamed");
    }
}
