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

pub(crate) fn choices(&[first, second]: &[EntryId; 2]) -> Choices<'static> {
    Choices {
        credentials: Some(second),
        fields: BTreeMap::from([("Reference".to_owned(), first)]),
        notes: Some("User-reviewed combined notes\nwith exact whitespace "),
    }
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn merge_plan_requires_exact_choices_for_two_three_and_eight_entries() -> std::io::Result<()> {
    for count in [2, 3, 8] {
        let mut vault = super::super::create("Synthetic planning only")?;
        let ids = seed(&mut vault, count);
        let (first_two, _) = ids
            .split_first_chunk::<2>()
            .ok_or_else(|| std::io::Error::other("Merge fixture needs two entries"))?;
        let [first, second] = *first_two;
        let plan = Plan::inspect(&vault, &ids, first).map_err(|error| {
            std::io::Error::other(format!("Could not inspect merge fixture: {error:?}"))
        })?;
        assert_eq!(plan.entries.len(), count);
        assert_eq!(plan.survivor, first);
        let mut reference_row = None;
        assert_eq!(
            plan.conflicts(|row, kind, key, id| {
                if kind == 3 && key == "Reference" && id == Some(first) {
                    reference_row = Some(row);
                }
            }),
            Some(())
        );
        let mut row_choice = Choices::default();
        assert_eq!(reference_row, Some(if count == 2 { 2 } else { 3 }));
        assert_eq!(
            plan.choose(
                &mut row_choice,
                reference_row
                    .ok_or_else(|| std::io::Error::other("Missing Reference conflict row"))?,
                first
            ),
            Some(())
        );
        assert_eq!(row_choice.fields.get("Reference"), Some(&first));
        assert!(plan.resolve(Choices::default()).is_err());
        let mut missing = choices(first_two);
        missing.credentials = None;
        assert!(plan.resolve(missing).is_err());
        let mut wrong = choices(first_two);
        wrong.fields.insert("Reference".into(), EntryId::new());
        assert!(plan.resolve(wrong).is_err());
        let resolved = plan.resolve(choices(first_two)).map_err(|error| {
            std::io::Error::other(format!("Could not resolve merge fixture: {error:?}"))
        })?;
        assert_eq!(resolved.credentials, Some(second));
        assert_eq!(resolved.fields.get("Reference"), Some(&first));
        assert_eq!(resolved.notes, choices(first_two).notes);
        assert_eq!(resolved.note_source, Some(first));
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
        let reverse = Plan::inspect(&vault, &reordered, first).map_err(|error| {
            std::io::Error::other(format!(
                "Could not inspect reordered merge fixture: {error:?}"
            ))
        })?;
        assert_eq!(plan.attachments, reverse.attachments);
    }
    Ok(())
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn merge_plan_refuses_duplicate_missing_and_unsupported_identity() -> std::io::Result<()> {
    let mut vault = super::super::create("Synthetic planning only")?;
    let ids = seed(&mut vault, 9);
    let (first_two, _) = ids
        .split_first_chunk::<2>()
        .ok_or_else(|| std::io::Error::other("Merge fixture needs two entries"))?;
    let [first, second] = *first_two;
    assert_eq!(
        Plan::inspect(&vault, &ids, first).err(),
        Some(Refusal::Selection)
    );
    assert_eq!(
        Plan::inspect(&vault, &[first, first], first).err(),
        Some(Refusal::Selection)
    );
    assert_eq!(
        Plan::inspect(&vault, &[first, EntryId::new()], first).err(),
        Some(Refusal::Selection)
    );
    vault
        .db
        .entry_mut(second)
        .ok_or_else(|| std::io::Error::other("Missing second merge fixture entry"))?
        .set_protected(" kpex_PASSKEY_fixture ", "fictional opaque marker");
    assert_eq!(
        Plan::inspect(&vault, first_two, first).err(),
        Some(Refusal::Unsupported)
    );
    Ok(())
}
