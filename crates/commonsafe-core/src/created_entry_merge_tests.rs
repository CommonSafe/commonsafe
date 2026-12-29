use super::*;
use keepass::db::EntryId;

pub(crate) fn seed(vault: &mut Vault, count: usize) -> Vec<EntryId> {
    (0..count)
        .map(|index| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Identical synthetic title");
            match index {
                0 => {
                    entry.set_unprotected(fields::USERNAME, "fictional username A");
                    entry.set_protected(fields::PASSWORD, "fictional password A");
                    entry.set_protected(fields::NOTES, "fictional notes A");
                    entry.set_protected("Reference", "one");
                    entry.add_attachment("receipt.txt", Value::protected(vec![5, 0, 1]));
                }
                1 => {
                    entry.set_unprotected(fields::USERNAME, "fictional username B");
                    entry.set_protected(fields::PASSWORD, "fictional password B");
                    entry.set_protected(
                        fields::OTP,
                        "otpauth://totp/Synthetic?secret=JBSWY3DPEHPK3PXP",
                    );
                    entry.set_unprotected(fields::NOTES, "fictional notes B");
                    entry.set_unprotected("Reference", "one");
                    entry.tags.push("Favorite".to_owned());
                    entry.add_attachment("receipt.txt", Value::unprotected(vec![5, 0, 2]));
                }
                2 => {
                    entry.set_unprotected("Other field", "plain metadata");
                    entry.add_attachment("receipt.txt (2)", Value::unprotected(vec![4, 4]));
                    entry.add_attachment("receipt.txt", Value::protected(vec![5, 0, 1]));
                }
                _ => {}
            }
            entry.tags.push(format!("group-{index}"));
            entry.id()
        })
        .collect()
}

pub(crate) fn choices(ids: &[EntryId]) -> Choices<'static> {
    Choices {
        credentials: Some(ids[1]),
        fields: BTreeMap::from([("Reference".to_owned(), ids[0])]),
        notes: Some("User-reviewed combined notes\nwith exact whitespace "),
    }
}

#[test]
fn merge_plan_requires_exact_choices_for_two_three_and_eight_entries() {
    for count in [2, 3, 8] {
        let mut vault = super::super::create("Synthetic planning only").unwrap();
        let ids = seed(&mut vault, count);
        let plan = Plan::inspect(&vault, &ids, ids[0]).unwrap();
        assert_eq!(plan.entries.len(), count);
        assert_eq!(plan.survivor, ids[0]);
        let mut reference_row = None;
        assert_eq!(
            plan.conflicts(|row, kind, key, id| {
                if kind == 3 && key == "Reference" && id == Some(ids[0]) {
                    reference_row = Some(row);
                }
            }),
            Some(())
        );
        let mut row_choice = Choices::default();
        assert_eq!(reference_row, Some(if count == 2 { 2 } else { 3 }));
        assert_eq!(
            plan.choose(&mut row_choice, reference_row.unwrap(), ids[0]),
            Some(())
        );
        assert_eq!(row_choice.fields.get("Reference"), Some(&ids[0]));
        assert!(plan.resolve(Choices::default()).is_err());
        let mut missing = choices(&ids);
        missing.credentials = None;
        assert!(plan.resolve(missing).is_err());
        let mut wrong = choices(&ids);
        wrong.fields.insert("Reference".into(), EntryId::new());
        assert!(plan.resolve(wrong).is_err());
        let resolved = plan.resolve(choices(&ids)).unwrap();
        assert_eq!(resolved.credentials, Some(ids[1]));
        assert_eq!(resolved.fields["Reference"], ids[0]);
        assert_eq!(resolved.notes, choices(&ids).notes);
        assert_eq!(resolved.note_source, Some(ids[0]));
        assert!(plan.protected_notes && plan.tags.contains(&"Favorite".to_owned()));
        assert_eq!(plan.attachments.len(), if count == 2 { 2 } else { 3 });
        let renamed = if count == 2 {
            "receipt.txt (2)"
        } else {
            "receipt.txt (3)"
        };
        assert!(plan.attachments.contains_key(renamed));
        let mut reordered = ids.clone();
        reordered.reverse();
        let reverse = Plan::inspect(&vault, &reordered, ids[0]).unwrap();
        assert_eq!(plan.attachments, reverse.attachments);
    }
}

#[test]
fn merge_plan_refuses_duplicate_missing_and_unsupported_identity() {
    let mut vault = super::super::create("Synthetic planning only").unwrap();
    let ids = seed(&mut vault, 9);
    assert_eq!(
        Plan::inspect(&vault, &ids, ids[0]).err(),
        Some(Refusal::Selection)
    );
    assert_eq!(
        Plan::inspect(&vault, &[ids[0], ids[0]], ids[0]).err(),
        Some(Refusal::Selection)
    );
    assert_eq!(
        Plan::inspect(&vault, &[ids[0], EntryId::new()], ids[0]).err(),
        Some(Refusal::Selection)
    );
    vault
        .db
        .entry_mut(ids[1])
        .unwrap()
        .set_protected(" kpex_PASSKEY_fixture ", "fictional opaque marker");
    assert_eq!(
        Plan::inspect(&vault, &ids[..2], ids[0]).err(),
        Some(Refusal::Unsupported)
    );
}
