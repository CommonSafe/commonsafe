use std::collections::HashMap;

use zeroize::Zeroize;

use super::{CustomDataItem, CustomDataValue, Database, Entry, Value};

impl Database {
    /// Wipe owned plaintext fields before releasing a CommonSafe session.
    pub fn wipe_owned_plaintext(&mut self) {
        for entry in self.entries.values_mut() {
            wipe_entry(entry);
        }
        for group in self.groups.values_mut() {
            group.name.zeroize();
            group.notes.zeroize();
            group.tags.zeroize();
            group.default_autotype_sequence.zeroize();
            wipe_custom_data(&mut group.custom_data);
        }
        for attachment in self.attachments.values_mut() {
            wipe_value(&mut attachment.data);
        }
        for icon in self.custom_icons.values_mut() {
            icon.name.zeroize();
            icon.data.zeroize();
        }
        self.meta.generator.zeroize();
        self.meta.database_name.zeroize();
        self.meta.database_description.zeroize();
        self.meta.default_username.zeroize();
        wipe_custom_data(&mut self.meta.custom_data);
    }
}

pub(super) fn wipe_entry(entry: &mut Entry) {
    for (mut name, mut value) in entry.fields.drain() {
        name.zeroize();
        wipe_value(&mut value);
    }
    entry.tags.zeroize();
    entry.override_url.zeroize();
    if let Some(autotype) = &mut entry.autotype {
        autotype.default_sequence.zeroize();
        for association in &mut autotype.associations {
            association.window.zeroize();
            association.sequence.zeroize();
        }
    }
    for (mut name, _) in entry.attachments.drain() {
        name.zeroize();
    }
    wipe_custom_data(&mut entry.custom_data);
    if let Some(history) = &mut entry.history {
        for previous in &mut history.entries {
            wipe_entry(previous);
        }
    }
}

fn wipe_value<T: Zeroize>(value: &mut Value<T>) {
    if let Value::Unprotected(value) = value {
        value.zeroize();
    }
    // Protected values are already zeroized when their SecretBox is dropped.
}

fn wipe_custom_data(values: &mut HashMap<String, CustomDataItem>) {
    for (mut name, item) in values.drain() {
        name.zeroize();
        match item.value {
            Some(CustomDataValue::String(mut text)) => text.zeroize(),
            Some(CustomDataValue::Binary(mut bytes)) => bytes.zeroize(),
            None => {}
        }
    }
}
