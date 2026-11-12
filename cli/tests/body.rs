use aiwf::body::{open_questions, requirement_ids, scenarios};

const DOC: &str = "\
## Requirements

### BR-1: Evening boost

```markdown
### BR-99: an example inside a fence, never counted
- **Q-99** (owner: x): also not counted
```

~~~
### BR-98: another fence style
~~~

<!-- ### BR-97: inside a comment
- **Q-97** (owner: x): commented out -->

#### **BR-2** Daily cap

## Scenarios

### S-1: Boosted after 18:00 (BR-1, BR-2)

### S-2: BR-2 regression is fixed (BR-1)

### S-3: Whole range (BR-1–BR-3)

### S-4: Missing citation

## Decisions

- **Q-7** would be ignored here: it's not under Open questions
";

#[test]
fn reads_ids_and_scenarios_outside_fences_and_comments() {
    assert_eq!(requirement_ids(DOC), ["BR-1", "BR-2"]);
    let found = scenarios(DOC);
    let brs = |id: &str| found.iter().find(|s| s.id == id).map(|s| s.brs.clone()).unwrap();
    assert_eq!(brs("S-1"), ["BR-1", "BR-2"]);
    assert_eq!(brs("S-2"), ["BR-1"], "a BR in the title is not a citation");
    assert_eq!(brs("S-3"), ["BR-1", "BR-2", "BR-3"]);
    assert!(brs("S-4").is_empty());
}

/// Every plausible way an author writes an open question must be caught: as an open question, or
/// as a malformed item (which the gate reports as an error). None may pass silently.
#[test]
fn every_plausible_open_question_format_is_caught() {
    for (heading, item) in [
        ("## Open questions", "- **Q-1** (owner: X): canonical"),
        ("## Open questions", "- Q-1 (owner: X): no bold"),
        ("## Open questions", "1. **Q-1** numbered"),
        ("## Open questions", "- **Q-1:** colon inside the bold"),
        ("## Open questions", "- **Q-1 (owner: X)**: owner inside the bold"),
        ("## Open questions", "- [ ] **Q-1** task-list item"),
        ("## 8. Open questions", "- **Q-1** numbered heading"),
        ("## Open questions (Finance)", "- **Q-1** suffixed heading"),
        ("## Open questions", "* **Q-1** star bullet"),
        ("## Open questions", "- which GL do we use? (no id at all)"),
    ] {
        let open = open_questions(&format!("{heading}\n\n{item}\n"));
        assert!(open.any(), "slipped through: {heading} / {item}");
    }
}

#[test]
fn an_empty_section_or_none_means_no_open_questions() {
    assert!(!open_questions("## Open questions\n\n## Decisions\n- **D-1** done\n").any());
    assert!(!open_questions("## Open questions\n\n- None\n").any());
    assert!(!open_questions("## Open questions\n\n<!-- - **Q-1** (owner: x): example -->\n").any());
    let open = open_questions("## Open questions\n\n- which GL?\n- **Q-2** (owner: F): cap?\n");
    assert_eq!((open.ids(), &open.malformed), (vec!["Q-2"], &vec!["which GL?".to_owned()]));
    let scoped = open_questions("## Open questions\n\n- **Q-3** (owner: F, blocks: BR-4, BR-6–BR-7): cap?\n");
    assert_eq!(scoped.questions[0].blocks, ["BR-6", "BR-7", "BR-4"]);
}
