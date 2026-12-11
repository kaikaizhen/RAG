//! 搜尋候選後，以資料庫與成員資格確認內容和範圍。
use std::{collections::{HashMap, HashSet}, sync::Arc};
use lib_app::lib_http::{ApiError, HttpError, StatusCode};
use serde::{Deserialize, Serialize};
use crate::{db::{question::QuestionRepository, space::SpaceRepository}, knowledge::type_filter, rag::{RagGateway, RagScope}, space::{SpaceContext, roles::permissions::KNOWLEDGE_READ, scope}};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SearchOptions {
    pub evidence_score_threshold: f64, pub similar_score_threshold: f64, pub evidence_relative_margin: f64,
    pub max_evidence: usize, pub max_similar: usize, pub search_limit: i32,
    pub default_token_budget: i32, pub max_token_budget: i32,
}
impl Default for SearchOptions {
    fn default() -> Self { Self { evidence_score_threshold: 0.70, similar_score_threshold: 0.50, evidence_relative_margin: 0.15, max_evidence: 5, max_similar: 3, search_limit: 20, default_token_budget: 8000, max_token_budget: 32000 } }
}
impl SearchOptions {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(self.similar_score_threshold > 0.0 && self.similar_score_threshold <= self.evidence_score_threshold && self.evidence_score_threshold <= 1.0) { return Err("ContextRuntime: require 0 < SimilarScoreThreshold <= EvidenceScoreThreshold <= 1"); }
        if !(0.0..=1.0).contains(&self.evidence_relative_margin) { return Err("ContextRuntime: EvidenceRelativeMargin must be 0-1"); }
        if self.max_evidence == 0 || !(1..=50).contains(&self.search_limit) { return Err("ContextRuntime: invalid MaxEvidence / MaxSimilar / SearchLimit"); }
        if self.default_token_budget <= 0 || self.max_token_budget < self.default_token_budget { return Err("ContextRuntime: invalid token budget"); }
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeItem {
    #[serde(rename = "questionID")] question_id: i32,
    question: String, answer: String, score: f64, status: String,
    #[serde(rename = "spaceID")] space_id: i32,
    space_key: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    #[serde(rename = "spaceID")] space_id: i32,
    space_key: String, scope: String,
    #[serde(rename = "searchedSpaceIDs")] searched_space_ids: Vec<i32>,
    status: &'static str, evidence: Vec<KnowledgeItem>, similar: Vec<KnowledgeItem>, notice: &'static str,
}
pub struct KnowledgeSearch { pub questions: Arc<dyn QuestionRepository>, pub spaces: Arc<dyn SpaceRepository>, pub gateway: Arc<dyn RagGateway>, pub options: SearchOptions }
impl KnowledgeSearch {
    pub async fn search(&self, space: &SpaceContext, query: &str, kind: Option<&str>, requested_scope: Option<&str>, token_spaces: &HashSet<i32>) -> Result<SearchResult, ApiError> {
        if !space.has_permission(KNOWLEDGE_READ) { return Err(HttpError::new(StatusCode::FORBIDDEN, "Forbidden").into()); }
        if query.trim().is_empty() || query.encode_utf16().count() > 2000 { return Err(HttpError::new(StatusCode::BAD_REQUEST, "query must be 1-2000 characters").into()); }
        let selected = scope::validate(requested_scope)?;
        let memberships = self.spaces.active_memberships(space.user_id).await?;
        let spaces = scope::resolve(space, &memberships, selected, token_spaces);
        let ids: Vec<i32> = spaces.iter().map(|s| s.space_id).collect();
        let kind = type_filter::normalize(kind)?;
        let rag_scope = RagScope::for_search(space, &ids).expect("已解析的空間範圍有效");
        let hits = self.gateway.search(&rag_scope, query, self.options.search_limit, kind.as_deref()).await?;
        let mut candidates: Vec<_> = hits.into_iter().filter_map(|hit| {
            let reference = hit.reference_id.as_ref()?;
            if !reference.bytes().all(|c| c.is_ascii_digit()) { return None; }
            let id = reference.parse::<i32>().ok().filter(|id| *id > 0)?;
            Some((id, hit))
        }).collect();
        let records = self.questions.in_spaces(&candidates.iter().map(|(id, _)| *id).collect::<Vec<_>>(), &ids).await?;
        let records: HashMap<_, _> = records.into_iter().map(|q| (q.id, q)).collect();
        candidates.sort_by(|a, b| b.1.score.total_cmp(&a.1.score));
        let mut seen = HashSet::new();
        let eligible: Vec<_> = candidates.into_iter().filter(|(id, _)| seen.insert(*id) && records.get(id).is_some_and(|q| q.status != "Superseded")).collect();
        let top = eligible.first().map_or(0.0, |(_, hit)| hit.score);
        let mut evidence = Vec::new(); let mut similar = Vec::new();
        for (id, hit) in eligible {
            let q = &records[&id];
            let item = KnowledgeItem { question_id: id, question: q.question.clone().unwrap_or_default(), answer: q.answer.clone().unwrap_or_default(), score: (hit.score * 10000.0).round_ties_even() / 10000.0, status: q.status.clone(), space_id: q.space_id, space_key: spaces.iter().find(|s| s.space_id == q.space_id).map(|s| s.space_key.clone()).unwrap_or_default() };
            if hit.score >= self.options.evidence_score_threshold && hit.score >= top - self.options.evidence_relative_margin {
                if evidence.len() < self.options.max_evidence { evidence.push(item); }
            } else if hit.score >= self.options.similar_score_threshold && similar.len() < self.options.max_similar { similar.push(item); }
        }
        let status = if evidence.iter().any(|e| e.status == "Verified") { "grounded" } else if !evidence.is_empty() { "partial" } else { "insufficient" };
        let notice = if status == "insufficient" { "知識庫中沒有足夠依據。similar 僅為類似答案，不可當作依據；請改由你自己的判斷或向使用者確認。" } else { "evidence 為知識庫中的依據；status 為 Stale / Inferred 者可信度較低。similar 僅為類似答案，不可當作依據。" };
        Ok(SearchResult { space_id: space.space_id, space_key: space.space_key.clone(), scope: selected.into(), searched_space_ids: ids, status, evidence, similar, notice })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_thresholds_and_limits_are_rejected() {
        assert!(SearchOptions::default().validate().is_ok());
        assert!(SearchOptions { similar_score_threshold: 0.8, ..Default::default() }.validate().is_err());
        assert!(SearchOptions { evidence_relative_margin: -0.1, ..Default::default() }.validate().is_err());
        assert!(SearchOptions { search_limit: 51, ..Default::default() }.validate().is_err());
        assert!(SearchOptions { max_token_budget: 10, ..Default::default() }.validate().is_err());
    }
}
