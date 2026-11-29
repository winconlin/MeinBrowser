use super::*;
pub(super) fn collect<'s>(
    index: &Index<'s>,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<BTreeMap<Key, Entry<'s>>, Error> {
    let mut result = BTreeMap::new();
    for &(source, root) in lists {
        let document = index.document(source).expect("Quelle");
        let mut list = root;
        while let Some(attribute) = child(document, list, "ExtendedAttribute") {
            let at = location(document, source, attribute);
            let mut pending = vec![attribute];
            let mut tokens = Vec::new();
            let mut flag = 0;
            while let Some(id) = pending.pop() {
                work.spend(1, Some(&at))?;
                if let NodeKind::Token(kind) = document.node(id).expect("Attribut").kind {
                    let text = document.text(id).expect("Token");
                    if tokens.is_empty() {
                        flag = match text {
                            "LegacyLenientThis" => LENIENT,
                            "LegacyNoInterfaceObject" => NO_OBJECT,
                            "LegacyOverrideBuiltIns" => OVERRIDE,
                            "LegacyTreatNonObjectAsNull" => TREAT,
                            "LegacyUnenumerableNamedProperties" => UNENUM,
                            "LegacyUnforgeable" => UNFORGE,
                            "LegacyNamespace" => NAMESPACE,
                            "LegacyWindowAlias" => ALIAS,
                            _ => break,
                        };
                        if flag == ALIAS {
                            tokens.push((kind, text));
                            break;
                        }
                    }
                    tokens.push((kind, text));
                } else {
                    pending.extend(document.children(id).rev());
                }
            }
            if !tokens.is_empty() {
                let namespace = if flag == NAMESPACE {
                    if tokens.len() != 3
                        || tokens[1].1 != "="
                        || tokens[2].0 != lexer::Kind::Identifier
                    {
                        return Err(error(ErrorKind::LegacyForm, Some(&at)));
                    }
                    work.spend(tokens[2].1.len() as u64, Some(&at))?;
                    Some(tokens[2].1)
                } else {
                    if tokens.len() != 1 {
                        return Err(error(ErrorKind::LegacyForm, Some(&at)));
                    }
                    None
                };
                let entry = result.entry((source, root)).or_insert_with(|| Entry {
                    mask: 0,
                    namespace: None,
                    location: at.clone(),
                });
                if let Some(name) = namespace {
                    if entry.namespace.is_some_and(|previous| previous != name) {
                        return Err(error(ErrorKind::LegacyNamespaceDuplicate, Some(&at)));
                    }
                    entry.namespace = Some(name);
                }
                entry.mask |= flag;
            }
            list = child(document, list, "ExtendedAttributes").expect("Rest");
        }
    }
    Ok(result)
}
