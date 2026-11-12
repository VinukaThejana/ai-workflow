//! The approval and coverage gates: the rules that make PRD → spec → tickets a chain.
//!
//! "Approved" is `status: approved` in the tree being validated. Merging into the specs repo's
//! protected base branch, after review, is what makes it real (see `docs/specs-repo-setup.md`).
//! What a later document was written from is pinned by content hash (see [`crate::hashes`]), so
//! the gates need no git history and work the same for squash, rebase and merge commits.
//!
//! | Gate | Strength |
//! |---|---|
//! | Open questions are readable; an approved spec has none; an approved PRD has only questions scoped to requirements (`blocks: BR-n`) | error |
//! | Requirement and scenario ids are unique | error |
//! | A spec cites a PRD, or records `prdOverride` | warning for the override |
//! | An approved spec needs its PRD approved | error |
//! | Every pinned BR exists, isn't blocked by an open question, and still has the pinned text | error / error / warning |
//! | Every in-scope BR is covered by a scenario, or deferred with a reason | error if neither, warning if deferred |
//! | Every scenario cites a BR, and only BRs the spec has in scope | error |
//! | Tickets need an approved spec; tickets written from an older spec are stale | error / warning |
//! | `full`: exactly one QA ticket covering every scenario. `lite`: at most two other tickets, QA optional | error |
//! | Ticket numbers unique; tickets target pinned repos; cite only the spec's scenarios and BRs | error |
//! | A ticket's implemented contract is the spec's contract section for its layer, verbatim | error |
//!
//! Warnings never fail validation, but they are always printed, so reviewers see them.

use crate::body::{Scenario, duplicates, open_questions, requirement_ids, scenarios};
use crate::hashes::{requirement_hashes, spec_hash};
use crate::issues::Issue;
use crate::schema::{DocStatus, PrdHeader, SpecHeader, SpecSize, TicketHeader};
use crate::validate::{Doc, QA_LAYER, spec_folder_of_ticket};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The most non-QA tickets a `lite` spec may have.
pub const LITE_TICKET_LIMIT: usize = 2;

/// Runs every gate.
pub(crate) fn check_gates(prds: &[Doc<PrdHeader>], specs: &[Doc<SpecHeader>], tickets: &[Doc<TicketHeader>]) -> Vec<Issue> {
    let mut issues = Vec::new();
    for prd in prds {
        issues.extend(check_prd(prd));
    }
    for spec in specs {
        issues.extend(check_spec(spec, prds));
    }
    let by_spec: BTreeMap<&str, Vec<&Doc<TicketHeader>>> = tickets.iter().fold(BTreeMap::new(), |mut map, ticket| {
        map.entry(spec_folder_of_ticket(&ticket.file)).or_default().push(ticket);
        map
    });
    for (folder, tickets) in by_spec {
        if let Some(spec) = specs.iter().find(|spec| spec.file == format!("{folder}/spec.md")) {
            issues.extend(check_tickets(spec, &tickets));
        }
    }
    issues
}

fn check_prd(prd: &Doc<PrdHeader>) -> Vec<Issue> {
    let file = prd.file.as_str();
    let ids = requirement_ids(&prd.body);
    let mut issues: Vec<Issue> = duplicates(ids.iter())
        .into_iter()
        .map(|id| Issue::error(file, format!("{id} is used by more than one requirement; ids are never reused")))
        .collect();

    let open = open_questions(&prd.body);
    issues.extend(malformed(file, &open.malformed));
    for question in &open.questions {
        for br in question.blocks.iter().filter(|br| !ids.contains(br)) {
            issues.push(Issue::error(file, format!("{} blocks {br}, which this PRD doesn't define", question.id)));
        }
    }
    let unscoped = open.unscoped();
    if prd.header.status == DocStatus::Approved && (!unscoped.is_empty() || !open.malformed.is_empty()) {
        issues.push(Issue::error(
            file,
            format!(
                "is marked approved but has open question(s) that hold up the whole PRD ({}); answer them, scope each to the requirements it blocks (`blocks: BR-n`), or set status: draft",
                unscoped.join(", ")
            ),
        ));
    }
    issues
}

fn malformed(file: &str, items: &[String]) -> Vec<Issue> {
    items
        .iter()
        .map(|item| Issue::error(file, format!("open question without an id: \"{item}\"; write it as `- **Q-n** (owner: …): …`, or `- None`")))
        .collect()
}

fn check_spec(spec: &Doc<SpecHeader>, prds: &[Doc<PrdHeader>]) -> Vec<Issue> {
    let file = spec.file.as_str();
    let header = &spec.header;
    let scenarios = scenarios(&spec.body);
    let mut issues = Vec::new();

    let open = open_questions(&spec.body);
    issues.extend(malformed(file, &open.malformed));
    if header.status == DocStatus::Approved && open.any() {
        issues.push(Issue::error(file, format!("is marked approved but has open question(s) ({}); answer them or set status: draft", open.ids().join(", "))));
    }

    for id in duplicates(scenarios.iter().map(|scenario| scenario.id.as_str())) {
        issues.push(Issue::error(file, format!("scenario {id} appears more than once")));
    }
    if scenarios.is_empty() {
        issues.push(Issue::error(file, "has no scenarios; add `### S-1: <name> (BR-n)` headings under Scenarios"));
    }
    for scenario in scenarios.iter().filter(|scenario| scenario.brs.is_empty()) {
        issues.push(Issue::error(file, format!("scenario {} cites no requirement; name its BRs, e.g. `### {}: … (BR-3)`", scenario.id, scenario.id)));
    }

    match (&header.prd, &header.prd_override) {
        (Some(_), Some(_)) => issues.push(Issue::error(file, "has both prd and prdOverride; keep prd, and drop the override")),
        (None, Some(reason)) => issues.push(Issue::warning(file, format!("has no PRD (prdOverride): {reason}"))),
        (None, None) => issues.push(Issue::error(file, "must cite a PRD (prd) or explain why it has none (prdOverride)")),
        (Some(_), None) => {}
    }

    match &header.prd {
        Some(prd) => {
            let prd_path = format!("prds/{}/prd.md", prd.area);
            let Some(prd_doc) = prds.iter().find(|doc| doc.file == prd_path) else {
                issues.push(Issue::error(file, format!("prd.area '{}' has no {prd_path}", prd.area)));
                return issues;
            };
            if header.status == DocStatus::Approved && prd_doc.header.status != DocStatus::Approved {
                issues.push(Issue::error(file, format!("is approved, but {prd_path} isn't; approve them together, or the PRD first")));
            }
            if prd.brs.is_empty() {
                issues.push(Issue::error(file, "prd.brs is empty; pin every requirement this spec answers for (`aiwf hash prd <area>`)"));
            }

            let current = requirement_hashes(&prd_doc.body);
            let prd_open = open_questions(&prd_doc.body);
            let blocked: BTreeMap<&str, &str> = prd_open
                .questions
                .iter()
                .flat_map(|question| question.blocks.iter().map(move |br| (br.as_str(), question.id.as_str())))
                .collect();
            for (br, pinned) in &prd.brs {
                match current.get(&**br) {
                    None => issues.push(Issue::error(file, format!("prd.brs pins {br}, which {prd_path} doesn't define"))),
                    Some(now) if now != &**pinned => issues.push(Issue::warning(
                        file,
                        format!("{br} changed in {prd_path} since this spec pinned it ({pinned} → {now}); check the spec still answers it, then re-pin with `aiwf hash prd {}`", prd.area),
                    )),
                    Some(_) => {}
                }
                if let Some(question) = blocked.get(&**br) {
                    issues.push(Issue::error(file, format!("{br} is blocked by open question {question} in {prd_path}; it must be answered before this spec can rely on it")));
                }
            }

            let in_scope: BTreeSet<&str> = prd.brs.keys().map(|br| &**br).collect();
            for scenario in &scenarios {
                for br in scenario.brs.iter().filter(|br| !in_scope.contains(br.as_str())) {
                    issues.push(Issue::error(file, format!("scenario {} cites {br}, which isn't in prd.brs", scenario.id)));
                }
            }
            issues.extend(coverage(file, &in_scope, &scenarios, header));
        }
        None => {
            let defined: HashSet<String> = prds.iter().flat_map(|prd| requirement_ids(&prd.body)).collect();
            for scenario in &scenarios {
                for br in scenario.brs.iter().filter(|br| !defined.contains(*br)) {
                    issues.push(Issue::error(file, format!("scenario {} cites {br}, which no PRD defines", scenario.id)));
                }
            }
            if !header.deferred_brs.is_empty() {
                issues.push(Issue::error(file, "deferredBrs needs prd: requirements are deferred from a PRD's scope"));
            }
        }
    }
    issues
}

/// Every in-scope BR is cited by a scenario, or deferred with a reason (shown as a warning).
fn coverage(file: &str, in_scope: &BTreeSet<&str>, scenarios: &[Scenario], header: &SpecHeader) -> Vec<Issue> {
    let covered: HashSet<&str> = scenarios.iter().flat_map(|scenario| scenario.brs.iter().map(String::as_str)).collect();
    let deferred: BTreeMap<&str, &str> = header.deferred_brs.iter().map(|br| (&*br.id, &*br.reason)).collect();
    let mut issues = Vec::new();
    for br in deferred.keys().filter(|br| !in_scope.contains(*br)) {
        issues.push(Issue::error(file, format!("deferredBrs lists {br}, which isn't in prd.brs")));
    }
    for br in in_scope.iter().filter(|br| !covered.contains(**br)) {
        issues.push(match deferred.get(br) {
            Some(reason) => Issue::warning(file, format!("{br} is in scope but deferred: {reason}")),
            None => Issue::error(file, format!("{br} is in scope but no scenario covers it; add a scenario, or move it to deferredBrs with a reason")),
        });
    }
    issues
}

/// Tickets need an approved spec they were written from; the size rules; QA coverage; and each
/// ticket's implemented contract copied verbatim from the spec.
fn check_tickets(spec: &Doc<SpecHeader>, tickets: &[&Doc<TicketHeader>]) -> Vec<Issue> {
    let first = tickets.first().map_or(spec.file.as_str(), |ticket| ticket.file.as_str());
    let mut issues = Vec::new();

    if spec.header.status != DocStatus::Approved {
        issues.push(Issue::error(first, format!("tickets need an approved spec, and {} is still a draft", spec.file)));
    }
    let current = spec_hash(&spec.body);
    if let Some(stale) = tickets.iter().find(|ticket| *ticket.header.spec_hash != current) {
        issues.push(Issue::warning(
            &stale.file,
            format!("{} changed since these tickets were written (specHash {} → {current}); re-run /tickets", spec.file, stale.header.spec_hash),
        ));
    }

    let scenarios = scenarios(&spec.body);
    let scenario_ids: BTreeSet<&str> = scenarios.iter().map(|scenario| scenario.id.as_str()).collect();
    let spec_brs: HashSet<&str> = match &spec.header.prd {
        Some(prd) => prd.brs.keys().map(|br| &**br).collect(),
        None => scenarios.iter().flat_map(|scenario| scenario.brs.iter().map(String::as_str)).collect(),
    };

    let qa: Vec<&&Doc<TicketHeader>> = tickets.iter().filter(|ticket| &*ticket.header.layer == QA_LAYER).collect();
    let others = tickets.len() - qa.len();
    match (spec.header.size, qa.as_slice()) {
        (SpecSize::Full, []) => {
            issues.push(Issue::error(first, "has no qa ticket; a full-size spec needs one integration ticket (layer: qa) covering every scenario"));
        }
        (_, [_, _, ..]) => {
            let files: Vec<&str> = qa.iter().map(|ticket| ticket.file.as_str()).collect();
            issues.push(Issue::error(first, format!("has {} qa tickets ({}); keep one", qa.len(), files.join(", "))));
        }
        (_, [only]) => {
            let covered: HashSet<&str> = only.header.scenarios.iter().map(|id| &**id).collect();
            let missing: Vec<&str> = scenario_ids.iter().copied().filter(|id| !covered.contains(id)).collect();
            if !missing.is_empty() {
                issues.push(Issue::error(&only.file, format!("the qa ticket must cover every scenario; missing {}", missing.join(", "))));
            }
        }
        (SpecSize::Lite, []) => {}
    }
    if spec.header.size == SpecSize::Lite && others > LITE_TICKET_LIMIT {
        issues.push(Issue::error(
            first,
            format!("a lite spec allows at most {LITE_TICKET_LIMIT} tickets besides qa, and this one has {others}; split the change or set size: full"),
        ));
    }

    let numbers: Vec<&str> = tickets.iter().filter_map(|ticket| ticket.file.rsplit('/').next()?.get(..2)).collect();
    for number in duplicates(numbers) {
        issues.push(Issue::error(first, format!("more than one ticket is numbered {number}; blockedBy would be ambiguous")));
    }

    let contracts = contract_sections(&spec.body);
    for ticket in tickets {
        if let Some(repo) = &ticket.header.repo
            && !spec.header.repos.contains_key(&**repo)
        {
            issues.push(Issue::error(&ticket.file, format!("targets {repo}, which the spec doesn't pin in repos:; drift can't check it")));
        }
        for id in ticket.header.scenarios.iter().filter(|id| !scenario_ids.contains(&***id)) {
            issues.push(Issue::error(&ticket.file, format!("cites scenario {id}, which {} doesn't define", spec.file)));
        }
        for br in ticket.header.brs.iter().filter(|br| !spec_brs.contains(&***br)) {
            issues.push(Issue::error(&ticket.file, format!("cites {br}, which isn't in the spec's scope")));
        }
        if &*ticket.header.layer != QA_LAYER {
            issues.extend(contract_copied(ticket, &contracts, &spec.file));
        }
    }
    issues
}

/// The spec's `### <layer-id>…` sections under `## Contracts`, without their heading line, keyed
/// by layer id.
fn contract_sections(body: &str) -> BTreeMap<String, String> {
    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    let mut in_contracts = false;
    let mut current: Option<String> = None;
    for line in body.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            in_contracts = heading.trim().eq_ignore_ascii_case("contracts");
            current = None;
        } else if let Some(heading) = line.strip_prefix("### ").filter(|_| in_contracts) {
            let id: String = heading.trim().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            current = (!id.is_empty()).then_some(id);
        } else if let Some(id) = &current {
            let section = sections.entry(id.clone()).or_default();
            section.push_str(line);
            section.push('\n');
        }
    }
    sections
}

/// The block under the ticket's `### What this ticket implements` heading.
fn implemented_block(body: &str) -> Option<String> {
    let mut block: Option<String> = None;
    for line in body.lines() {
        if line.starts_with("### ") || line.starts_with("## ") {
            if block.is_some() {
                break;
            }
            if line.trim_start_matches('#').trim().eq_ignore_ascii_case("what this ticket implements") {
                block = Some(String::new());
            }
        } else if let Some(text) = &mut block {
            text.push_str(line);
            text.push('\n');
        }
    }
    block
}

/// Lines with trailing whitespace and blank lines removed, for a whitespace-insensitive match.
fn normalized(text: &str) -> String {
    text.lines().map(str::trim_end).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

fn contract_copied(ticket: &Doc<TicketHeader>, contracts: &BTreeMap<String, String>, spec_file: &str) -> Option<Issue> {
    let layer = &*ticket.header.layer;
    let Some(contract) = contracts.get(layer) else {
        return Some(Issue::error(&ticket.file, format!("{spec_file} has no `### {layer}` contract section under Contracts")));
    };
    let Some(block) = implemented_block(&ticket.body) else {
        return Some(Issue::error(&ticket.file, "has no `### What this ticket implements` section"));
    };
    (!normalized(&block).contains(&normalized(contract))).then(|| {
        Issue::error(&ticket.file, format!("its implemented contract isn't the `### {layer}` section of {spec_file}, copied verbatim; copy it again"))
    })
}
