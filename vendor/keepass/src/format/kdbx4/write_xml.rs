//! Conservative comparison of authenticated XML against the modeled writer.
//! Digests are ephemeral and never returned outside the format check.

use std::{convert::TryFrom, io};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypt::ciphers::Cipher;

pub(super) fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Authenticated KDBX XML is outside the lossless write profile",
    )
}

type Hash = [u8; 32];

fn add_bytes(digest: &mut Sha256, bytes: &[u8]) {
    digest.update(bytes.len().to_le_bytes());
    digest.update(bytes);
}

struct Element<'a> {
    name: &'a [u8],
    content_start: usize,
    protected: bool,
    uuid: Option<&'a [u8]>,
    history_owner: Option<&'a [u8]>,
    child_seen: bool,
    text_seen: bool,
    digest: Sha256,
    unordered_name: Option<&'a [u8]>,
    unordered: Vec<Hash>,
}

impl<'a> Element<'a> {
    fn new(
        name: &'a [u8],
        tag: &BytesStart<'_>,
        parent: Option<&Self>,
        content_start: usize,
    ) -> io::Result<Self> {
        let parent_name = parent.map(|frame| frame.name);
        if (parent_name, name) == (Some(b"Meta"), b"Binaries") {
            return Err(unsupported());
        }
        let history_owner = match (parent_name, name) {
            (Some(b"Entry"), b"History") => {
                let owner = parent.ok_or_else(unsupported)?;
                if owner.history_owner.is_some() {
                    return Err(unsupported());
                }
                Some(owner.uuid.ok_or_else(unsupported)?)
            }
            (Some(b"History"), b"Entry") => Some(
                parent
                    .and_then(|frame| frame.history_owner)
                    .ok_or_else(unsupported)?,
            ),
            _ => None,
        };
        let mut digest = Sha256::new();
        let mut protected = false;
        let mut attribute_seen = false;
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|_| unsupported())?;
            if attribute_seen {
                return Err(unsupported());
            }
            attribute_seen = true;
            let value = attribute.value.as_bytes();
            match (parent_name, name, attribute.key.as_ref().as_bytes()) {
                (Some(b"String"), b"Value", b"Protected") if value == b"True" => protected = true,
                (Some(b"Binary"), b"Value", b"Ref")
                    if !value.is_empty() && value.iter().all(u8::is_ascii_digit) => {}
                _ => return Err(unsupported()),
            }
            digest.update([0]);
            add_bytes(&mut digest, attribute.key.as_ref().as_bytes());
            add_bytes(&mut digest, value);
        }
        if name.contains(&b':') {
            return Err(unsupported());
        }
        digest.update([1]);
        add_bytes(&mut digest, name);
        Ok(Self {
            name,
            content_start,
            protected,
            uuid: None,
            history_owner,
            child_seen: false,
            text_seen: false,
            digest,
            unordered_name: None,
            unordered: Vec::new(),
        })
    }

    fn flush_unordered(&mut self) {
        self.unordered.sort_unstable();
        for hash in self.unordered.drain(..) {
            self.digest.update([2]);
            self.digest.update(hash);
        }
        self.unordered_name = None;
    }

    fn child(&mut self, name: &'a [u8], hash: Hash) -> io::Result<()> {
        if self.protected || self.text_seen {
            return Err(unsupported());
        }
        self.child_seen = true;
        if self.unordered_name != Some(name) {
            self.flush_unordered();
        }
        // Only writer maps may change order. In particular group entries,
        // AutoType associations and history records remain ordered.
        if matches!(
            (self.name, name),
            (b"Entry", b"String" | b"Binary")
                | (b"CustomData", b"Item")
                | (b"CustomIcons", b"Icon")
                | (b"DeletedObjects", b"DeletedObject")
        ) {
            self.unordered_name = Some(name);
            self.unordered.push(hash);
        } else {
            self.digest.update([2]);
            self.digest.update(hash);
        }
        Ok(())
    }

    fn finish(
        mut self,
        raw_text: &[u8],
        decryptor: &mut dyn Cipher,
    ) -> io::Result<(&'a [u8], Hash)> {
        if self.name == b"Entry" {
            if let Some(owner) = self.history_owner {
                if self.uuid != Some(owner) {
                    return Err(unsupported());
                }
            }
        }
        self.flush_unordered();
        if self.child_seen {
            if self.text_seen {
                return Err(unsupported());
            }
        } else {
            self.digest.update([3]);
            if self.protected {
                let bytes = Zeroizing::new(STANDARD.decode(raw_text).map_err(|_| unsupported())?);
                let plaintext =
                    Zeroizing::new(decryptor.decrypt(&bytes).map_err(|_| unsupported())?);
                // The ordinary reader can recover lossy UTF-8. Write eligibility
                // requires exact protected text from the authenticated source.
                std::str::from_utf8(&plaintext).map_err(|_| unsupported())?;
                add_bytes(&mut self.digest, &plaintext);
            } else {
                add_bytes(&mut self.digest, raw_text);
            }
        }
        Ok((self.name, self.digest.finalize().into()))
    }
}

pub(super) fn fingerprint<'a>(
    xml: &'a [u8],
    decryptor: &mut dyn Cipher,
    cancelled: &mut dyn FnMut() -> bool,
) -> io::Result<Hash> {
    // The same size, token and depth budget applies to the authenticated
    // input and the comparison generated by the serializer.
    super::limits::check_xml(xml, cancelled)?;
    std::str::from_utf8(xml).map_err(|_| unsupported())?;
    let mut reader = Reader::from_reader(xml);
    let mut stack: Vec<Element<'a>> = Vec::new();
    let mut root = None;
    let mut events = 0usize;
    loop {
        if events % 256 == 0 {
            super::limits::check_cancelled(cancelled)?;
        }
        events += 1;
        let before = usize::try_from(reader.buffer_position()).map_err(|_| unsupported())?;
        let event = reader.read_event().map_err(|_| unsupported())?;
        let after = usize::try_from(reader.buffer_position()).map_err(|_| unsupported())?;
        let empty = matches!(event, Event::Empty(_));
        let finished = match event {
            Event::Start(tag) | Event::Empty(tag) => {
                if stack.is_empty() && (root.is_some() || tag.name().as_ref() != "KeePassFile") {
                    return Err(unsupported());
                }
                let parsed_name = tag.name();
                let parsed_name = parsed_name.as_ref().as_bytes();
                let name = xml
                    .get(before + 1..before + 1 + parsed_name.len())
                    .ok_or_else(unsupported)?;
                if name != parsed_name {
                    return Err(unsupported());
                }
                let frame = Element::new(name, &tag, stack.last(), after)?;
                if empty {
                    Some(frame.finish(&[], decryptor)?)
                } else {
                    stack.push(frame);
                    None
                }
            }
            Event::End(tag) => {
                let frame = stack.pop().ok_or_else(unsupported)?;
                if tag.name().as_ref().as_bytes() != frame.name {
                    return Err(unsupported());
                }
                let raw = xml
                    .get(frame.content_start..before)
                    .ok_or_else(unsupported)?;
                if frame.name == b"UUID" {
                    if let Some(parent) = stack.last_mut() {
                        if parent.name == b"Entry"
                            && (frame.child_seen || parent.uuid.replace(raw).is_some())
                        {
                            return Err(unsupported());
                        }
                    }
                }
                Some(frame.finish(raw, decryptor)?)
            }
            Event::Text(text) if text.as_ref().bytes().all(|byte| byte.is_ascii_whitespace()) => {
                None
            }
            Event::Text(_) | Event::GeneralRef(_) => {
                stack.last_mut().ok_or_else(unsupported)?.text_seen = true;
                None
            }
            Event::Eof if stack.is_empty() => return root.ok_or_else(unsupported),
            // Declarations, comments, CDATA, processing instructions and
            // namespaced data are outside this generated-XML profile.
            _ => return Err(unsupported()),
        };
        if let Some((name, hash)) = finished {
            if let Some(parent) = stack.last_mut() {
                parent.child(name, hash)?;
            } else if root.replace(hash).is_some() {
                return Err(unsupported());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crypt::ciphers::PlainCipher,
        db::{fields, Database},
        format::xml_db::{parse_xml, writer_xml},
    };

    fn project(xml: &[u8]) -> io::Result<Hash> {
        fingerprint(xml, &mut PlainCipher::new(&[]).unwrap(), &mut || false)
    }

    #[test]
    fn isolated_force_once_and_duplicate_strings_are_distinguished_from_the_modeled_writer() {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected(fields::TITLE, "Synthetic & title");
        entry.set_protected(fields::PASSWORD, "Synthetic protected");
        let clean = writer_xml(&db, &mut PlainCipher::new(&[]).unwrap()).unwrap();
        for changed in [
            clean.replacen(
                "</Meta>",
                "<MasterKeyChangeForceOnce>True</MasterKeyChangeForceOnce></Meta>",
                1,
            ),
            clean.replacen(
                "</String>",
                "</String><String><Key>Title</Key><Value>Synthetic &amp; title</Value></String>",
                1,
            ),
        ] {
            let read =
                parse_xml(changed.as_bytes(), &[], &mut PlainCipher::new(&[]).unwrap()).unwrap();
            let modeled = writer_xml(&read, &mut PlainCipher::new(&[]).unwrap()).unwrap();
            assert_eq!(
                project(clean.as_bytes()).unwrap(),
                project(modeled.as_bytes()).unwrap()
            );
            assert_ne!(
                project(changed.as_bytes()).unwrap(),
                project(modeled.as_bytes()).unwrap()
            );
        }
    }

    #[test]
    fn protected_content_and_ordered_history_affect_the_projection() {
        let a = br#"<KeePassFile><Root><Group><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><String><Key>Title</Key><Value>A</Value></String><String><Key>Password</Key><Value Protected="True">eA==</Value></String><History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>first</Tags></Entry><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>second</Tags></Entry></History></Entry></Group></Root></KeePassFile>"#;
        let b = br#"<KeePassFile><Root><Group><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><String><Key>Password</Key><Value Protected="True">eA==</Value></String><String><Key>Title</Key><Value>A</Value></String><History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>first</Tags></Entry><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>second</Tags></Entry></History></Entry></Group></Root></KeePassFile>"#;
        assert_eq!(project(a).unwrap(), project(b).unwrap());

        let a = std::str::from_utf8(a).unwrap();
        for changed in [
            a.replace("eA==", "eQ=="),
            a.replace(
                "<Tags>first</Tags></Entry><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>second</Tags>",
                "<Tags>second</Tags></Entry><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Tags>first</Tags>",
            ),
        ] {
            assert_ne!(
                project(a.as_bytes()).unwrap(),
                project(changed.as_bytes()).unwrap()
            );
        }
        for changed in [
            a.replace("eA==", "/w=="),
            a.replace(
                "Protected=\"True\"",
                "Protected=\"True\" Protected=\"True\"",
            ),
            a.replace(
                "Protected=\"True\"",
                "Protected=\"True\" label=\"unsupported\"",
            ),
            a.replace("<Tags>first</Tags>", "<e:Tags>first</e:Tags>"),
            a.replace("<Tags>first</Tags>", "<Tags><![CDATA[first]]></Tags>"),
            a.replace(
                "<History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID>",
                "<History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID>",
            ),
        ] {
            assert!(project(changed.as_bytes()).is_err());
        }
    }
}
