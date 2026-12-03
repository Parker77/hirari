//! Deterministic rule-based Japanese deinflection engine (modeled on Yomitan).

use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeinflectionCandidate {
    pub term: String,
    pub reasons: Vec<String>,
}

// Rule bitflags representing valid grammatical categories
const V1: u16 = 1 << 0; // Ichidan verb
const V5: u16 = 1 << 1; // Godan verb
const VS: u16 = 1 << 2; // Suru verb
const VK: u16 = 1 << 3; // Kuru verb
const ADJ_I: u16 = 1 << 4; // i-adjective
const IRU: u16 = 1 << 5; // Intermediate -iru / -eru stem
const ANY: u16 = 0xFFFF;

struct Rule {
    kana_in: &'static str,
    kana_out: &'static str,
    rules_in: u16,
    rules_out: u16,
    reason: &'static str,
}

static RULES: &[Rule] = &[
    // Polite forms
    Rule { kana_in: "ませんでした", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "polite negative past" },
    Rule { kana_in: "ません", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "polite negative" },
    Rule { kana_in: "ました", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "polite past" },
    Rule { kana_in: "ます", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "polite" },
    Rule { kana_in: "ましょう", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "polite volitional" },
    Rule { kana_in: "いました", kana_out: "う", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "います", kana_out: "う", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "きました", kana_out: "く", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "きます", kana_out: "く", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "ぎました", kana_out: "ぐ", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "ぎます", kana_out: "ぐ", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "しました", kana_out: "す", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "します", kana_out: "す", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "しました", kana_out: "する", rules_in: ANY, rules_out: VS, reason: "polite past" },
    Rule { kana_in: "します", kana_out: "する", rules_in: ANY, rules_out: VS, reason: "polite" },
    Rule { kana_in: "ちました", kana_out: "つ", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "ちます", kana_out: "つ", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "にました", kana_out: "ぬ", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "にます", kana_out: "ぬ", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "びました", kana_out: "ぶ", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "びます", kana_out: "ぶ", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "みました", kana_out: "む", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "みます", kana_out: "む", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "りました", kana_out: "る", rules_in: ANY, rules_out: V5, reason: "polite past" },
    Rule { kana_in: "ります", kana_out: "る", rules_in: ANY, rules_out: V5, reason: "polite" },
    Rule { kana_in: "きません", kana_out: "くる", rules_in: ANY, rules_out: VK, reason: "polite negative" },
    Rule { kana_in: "きました", kana_out: "くる", rules_in: ANY, rules_out: VK, reason: "polite past" },
    Rule { kana_in: "きます", kana_out: "くる", rules_in: ANY, rules_out: VK, reason: "polite" },
    Rule { kana_in: "来ます", kana_out: "来る", rules_in: ANY, rules_out: VK, reason: "polite" },
    Rule { kana_in: "来ました", kana_out: "来る", rules_in: ANY, rules_out: VK, reason: "polite past" },

    // Negative / i-adjective endings (chainable!)
    Rule { kana_in: "なかった", kana_out: "ない", rules_in: ANY, rules_out: ADJ_I, reason: "past" },
    Rule { kana_in: "なくて", kana_out: "ない", rules_in: ANY, rules_out: ADJ_I, reason: "-te" },
    Rule { kana_in: "なく", kana_out: "ない", rules_in: ANY, rules_out: ADJ_I, reason: "adverbial" },
    Rule { kana_in: "かった", kana_out: "い", rules_in: ANY, rules_out: ADJ_I, reason: "past" },
    Rule { kana_in: "くない", kana_out: "い", rules_in: ADJ_I, rules_out: ADJ_I, reason: "negative" },
    Rule { kana_in: "くて", kana_out: "い", rules_in: ANY, rules_out: ADJ_I, reason: "-te" },
    Rule { kana_in: "く", kana_out: "い", rules_in: ANY, rules_out: ADJ_I, reason: "adverbial" },
    Rule { kana_in: "さ", kana_out: "い", rules_in: ANY, rules_out: ADJ_I, reason: "noun form" },

    // Verb negative (-ない)
    Rule { kana_in: "ない", kana_out: "る", rules_in: ADJ_I, rules_out: V1, reason: "negative" },
    Rule { kana_in: "わない", kana_out: "う", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "かない", kana_out: "く", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "がない", kana_out: "ぐ", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "さない", kana_out: "す", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "たない", kana_out: "つ", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "なない", kana_out: "ぬ", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "ばない", kana_out: "ぶ", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "まない", kana_out: "む", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "らない", kana_out: "る", rules_in: ADJ_I, rules_out: V5, reason: "negative" },
    Rule { kana_in: "しない", kana_out: "する", rules_in: ADJ_I, rules_out: VS, reason: "negative" },
    Rule { kana_in: "こない", kana_out: "くる", rules_in: ADJ_I, rules_out: VK, reason: "negative" },
    Rule { kana_in: "来ない", kana_out: "来る", rules_in: ADJ_I, rules_out: VK, reason: "negative" },

    // Passive / Potential (ichidan result so it chains with negative/past/polite!)
    Rule { kana_in: "られる", kana_out: "る", rules_in: V1, rules_out: V1, reason: "passive/potential" },
    Rule { kana_in: "われる", kana_out: "う", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "かれる", kana_out: "く", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "がれる", kana_out: "ぐ", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "される", kana_out: "す", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "される", kana_out: "する", rules_in: V1, rules_out: VS, reason: "passive" },
    Rule { kana_in: "たれる", kana_out: "つ", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "なれる", kana_out: "ぬ", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "ばれる", kana_out: "ぶ", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "まれる", kana_out: "む", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "られる", kana_out: "る", rules_in: V1, rules_out: V5, reason: "passive" },
    Rule { kana_in: "れる", kana_out: "る", rules_in: V1, rules_out: V1, reason: "potential" },
    Rule { kana_in: "える", kana_out: "う", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "ける", kana_out: "く", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "げる", kana_out: "ぐ", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "せる", kana_out: "す", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "てる", kana_out: "つ", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "ねる", kana_out: "ぬ", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "べる", kana_out: "ぶ", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "める", kana_out: "む", rules_in: V1, rules_out: V5, reason: "potential" },
    Rule { kana_in: "れる", kana_out: "る", rules_in: V1, rules_out: V5, reason: "potential" },

    // Causative (ichidan result so it chains with passive: 食べさせられなかった -> 食べさせる -> 食べる!)
    Rule { kana_in: "させる", kana_out: "る", rules_in: V1, rules_out: V1, reason: "causative" },
    Rule { kana_in: "わせる", kana_out: "う", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "かせる", kana_out: "く", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "がせる", kana_out: "ぐ", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "させる", kana_out: "す", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "させる", kana_out: "する", rules_in: V1, rules_out: VS, reason: "causative" },
    Rule { kana_in: "たせる", kana_out: "つ", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "なせる", kana_out: "ぬ", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "ばせる", kana_out: "ぶ", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "ませる", kana_out: "む", rules_in: V1, rules_out: V5, reason: "causative" },
    Rule { kana_in: "らせる", kana_out: "る", rules_in: V1, rules_out: V5, reason: "causative" },

    // Progressive (-ている / -てる)
    Rule { kana_in: "ている", kana_out: "て", rules_in: V1, rules_out: IRU, reason: "progressive" },
    Rule { kana_in: "てる", kana_out: "て", rules_in: V1, rules_out: IRU, reason: "progressive" },
    Rule { kana_in: "でいる", kana_out: "で", rules_in: V1, rules_out: IRU, reason: "progressive" },
    Rule { kana_in: "でる", kana_out: "で", rules_in: V1, rules_out: IRU, reason: "progressive" },

    // Past (-た / -だ) and Te-form (-て / -で)
    Rule { kana_in: "た", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "past" },
    Rule { kana_in: "て", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "-te" },
    Rule { kana_in: "った", kana_out: "う", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "った", kana_out: "つ", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "った", kana_out: "る", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "って", kana_out: "う", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "って", kana_out: "つ", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "って", kana_out: "る", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "行った", kana_out: "行く", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "行って", kana_out: "行く", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "いた", kana_out: "く", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "いて", kana_out: "く", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "いだ", kana_out: "ぐ", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "いで", kana_out: "ぐ", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "した", kana_out: "す", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "して", kana_out: "す", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "した", kana_out: "する", rules_in: ANY, rules_out: VS, reason: "past" },
    Rule { kana_in: "して", kana_out: "する", rules_in: ANY, rules_out: VS, reason: "-te" },
    Rule { kana_in: "んだ", kana_out: "ぬ", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "んだ", kana_out: "ぶ", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "んだ", kana_out: "む", rules_in: ANY, rules_out: V5, reason: "past" },
    Rule { kana_in: "んで", kana_out: "ぬ", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "んで", kana_out: "ぶ", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "んで", kana_out: "む", rules_in: ANY, rules_out: V5, reason: "-te" },
    Rule { kana_in: "きた", kana_out: "くる", rules_in: ANY, rules_out: VK, reason: "past" },
    Rule { kana_in: "きて", kana_out: "くる", rules_in: ANY, rules_out: VK, reason: "-te" },
    Rule { kana_in: "来た", kana_out: "来る", rules_in: ANY, rules_out: VK, reason: "past" },
    Rule { kana_in: "来て", kana_out: "来る", rules_in: ANY, rules_out: VK, reason: "-te" },

    // Conditional (-ば / -たら) & Tai-form (-たい)
    Rule { kana_in: "れば", kana_out: "る", rules_in: ANY, rules_out: V1, reason: "conditional" },
    Rule { kana_in: "たら", kana_out: "た", rules_in: ANY, rules_out: ANY, reason: "conditional" },
    Rule { kana_in: "だら", kana_out: "だ", rules_in: ANY, rules_out: ANY, reason: "conditional" },
    Rule { kana_in: "たい", kana_out: "る", rules_in: ADJ_I, rules_out: V1, reason: "desiderative" },
    Rule { kana_in: "いたい", kana_out: "う", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "きたい", kana_out: "く", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "ぎたい", kana_out: "ぐ", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "したい", kana_out: "す", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "したい", kana_out: "する", rules_in: ADJ_I, rules_out: VS, reason: "desiderative" },
    Rule { kana_in: "ちたい", kana_out: "つ", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "びたい", kana_out: "ぶ", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "みたい", kana_out: "む", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
    Rule { kana_in: "りたい", kana_out: "る", rules_in: ADJ_I, rules_out: V5, reason: "desiderative" },
];

/// Deinflects a Japanese word/phrase into possible dictionary base forms with inflection chains.
pub fn deinflect(source: &str) -> Vec<DeinflectionCandidate> {
    const MAX_DEPTH: usize = 6;
    const MAX_RESULTS: usize = 64;

    let mut results = Vec::new();
    let mut visited: HashSet<(String, u16)> = HashSet::new();
    let mut queue: VecDeque<(String, u16, Vec<String>)> = VecDeque::new();

    visited.insert((source.to_string(), ANY));
    queue.push_back((source.to_string(), ANY, Vec::new()));

    while let Some((term, rules, reasons)) = queue.pop_front() {
        results.push(DeinflectionCandidate {
            term: term.clone(),
            reasons: reasons.clone(),
        });
        if results.len() >= MAX_RESULTS || reasons.len() >= MAX_DEPTH {
            continue;
        }

        for rule in RULES {
            if (rules & rule.rules_in) == 0 {
                continue;
            }
            if let Some(stem) = term.strip_suffix(rule.kana_in) {
                if stem.is_empty() && rule.kana_out.len() <= 3 {
                    // Avoid degenerating a suffix alone into a bare 1-char ending like "る"
                    continue;
                }
                let next_term = format!("{stem}{}", rule.kana_out);
                if visited.insert((next_term.clone(), rule.rules_out)) {
                    let mut next_reasons = Vec::with_capacity(reasons.len() + 1);
                    next_reasons.push(rule.reason.to_string());
                    next_reasons.extend(reasons.iter().cloned());
                    queue.push_back((next_term, rule.rules_out, next_reasons));
                }
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_complex_causative_passive_negative_past() {
        let candidates = deinflect("食べさせられなかった");
        let found = candidates.iter().find(|c| c.term == "食べる");
        assert!(
            found.is_some(),
            "Expected '食べる' in deinflection candidates, got: {candidates:?}"
        );
        let reasons = &found.unwrap().reasons;
        assert!(reasons.contains(&"causative".to_string()));
        assert!(reasons.contains(&"past".to_string()));
    }

    #[test]
    fn test_progressive_and_polite() {
        let c1 = deinflect("食べていた");
        assert!(c1.iter().any(|c| c.term == "食べる"));
        let c2 = deinflect("行きました");
        assert!(c2.iter().any(|c| c.term == "行く"));
    }
}
