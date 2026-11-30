use super::*;
pub(super) fn collect<'s>(
    index: &Index<'s>,
    limits: Limits,
    budget: &Budget,
) -> Result<Metadata<'s>, Error> {
    let work = Work { limits, budget };
    work.spend(0, None)?;
    let mut result = Metadata {
        lists: BTreeMap::new(),
        attributes: 0,
        unknown: 0,
        first_unknown: None,
    };
    let mut nodes = 0;
    let mut names = 0;
    for source in 0..index.sources() {
        let document = index.document(source).expect("Quelle");
        nodes = work.reserve(
            nodes,
            document.len(),
            limits.source_nodes,
            Limit::SourceNodes,
            None,
        )?;
        work.spend(
            u64::try_from(document.len()).expect("Knotenzahl passt in u64"),
            None,
        )?;
        for (id, node) in document.nodes() {
            if node.kind != Kind::Production("ExtendedAttributeList") {
                continue;
            }
            let Some(mut next) = child(document, id, "ExtendedAttribute") else {
                continue;
            };
            let at = location(document, source, id);
            work.reserve(result.lists.len(), 1, limits.lists, Limit::Lists, Some(&at))?;
            let mut attributes = Vec::new();
            let mut list = id;
            loop {
                let at = location(document, source, next);
                result.attributes = work.reserve(
                    result.attributes,
                    1,
                    limits.attributes,
                    Limit::Attributes,
                    Some(&at),
                )?;
                let attribute = attribute(document, next, at, &work, &mut names)?;
                if attribute.known.is_none() {
                    result.unknown = result.unknown.saturating_add(1);
                    result
                        .first_unknown
                        .get_or_insert_with(|| attribute.location.clone());
                }
                attributes.push(attribute);
                list = child(document, list, "ExtendedAttributes").expect("Attributrest");
                let Some(attribute) = child(document, list, "ExtendedAttribute") else {
                    break;
                };
                next = attribute;
            }
            result.lists.insert(
                (source, id),
                List {
                    location: location(document, source, id),
                    attributes,
                },
            );
        }
    }
    Ok(result)
}
fn child(document: &Document<'_>, parent: NodeId, name: &'static str) -> Option<NodeId> {
    document.children(parent).find(|&id| {
        document
            .node(id)
            .is_some_and(|n| n.kind == Kind::Production(name))
    })
}
fn location(document: &Document<'_>, source: usize, id: NodeId) -> Location {
    Location {
        source,
        node: Some(id),
        span: document.node(id).expect("Knoten").span.clone(),
    }
}
struct Tokens<'a, 's, 'b> {
    document: &'a Document<'s>,
    pending: Vec<NodeId>,
    work: &'a Work<'b>,
    at: &'a Location,
}
impl<'s> Tokens<'_, 's, '_> {
    fn next(&mut self) -> Result<Option<(TokenKind, &'s str)>, Error> {
        while let Some(id) = self.pending.pop() {
            self.work.spend(1, Some(self.at))?;
            match self.document.node(id).expect("Knoten").kind {
                Kind::Token(kind) => {
                    return Ok(Some((kind, self.document.text(id).expect("Token"))));
                }
                Kind::Production(_) => {
                    for child in self.document.children(id).rev() {
                        self.work.spend(1, Some(self.at))?;
                        self.pending.push(child);
                    }
                }
            }
        }
        Ok(None)
    }
    fn expect(&mut self, text: &str) -> Result<(), Error> {
        if self.next()?.is_some_and(|(_, t)| t == text) {
            Ok(())
        } else {
            Err(error(ErrorKind::Form, Some(self.at)))
        }
    }
    fn identifier(&mut self, names: &mut usize) -> Result<&'s str, Error> {
        let Some((TokenKind::Identifier, name)) = self.next()? else {
            return Err(error(ErrorKind::Form, Some(self.at)));
        };
        *names = self.work.reserve(
            *names,
            1,
            self.work.limits.names,
            Limit::Names,
            Some(self.at),
        )?;
        Ok(name)
    }
    fn end(&mut self) -> Result<(), Error> {
        if self.next()?.is_none() {
            Ok(())
        } else {
            Err(error(ErrorKind::Form, Some(self.at)))
        }
    }
}
fn attribute<'s>(
    document: &Document<'s>,
    id: NodeId,
    at: Location,
    work: &Work<'_>,
    names: &mut usize,
) -> Result<Attribute<'s>, Error> {
    let mut tokens = Tokens {
        document,
        pending: vec![id],
        work,
        at: &at,
    };
    let Some((_, name)) = tokens.next()? else {
        return Err(error(ErrorKind::Form, Some(&at)));
    };
    let known = Known::from_name(name);
    let value = match known {
        None => Value::Opaque,
        Some(Known::LegacyFactoryFunction) => {
            tokens.expect("=")?;
            let name = tokens.identifier(names)?;
            tokens.expect("(")?;
            Value::Factory(name)
        }
        Some(Known::PutForwards | Known::LegacyNamespace) => {
            tokens.expect("=")?;
            let name = tokens.identifier(names)?;
            tokens.end()?;
            Value::Identifier(name)
        }
        Some(Known::Exposed | Known::Global | Known::LegacyWindowAlias) => {
            tokens.expect("=")?;
            let Some((kind, text)) = tokens.next()? else {
                return Err(error(ErrorKind::Form, Some(&at)));
            };
            let value = if text == "*" && known == Some(Known::Exposed) {
                Value::Wildcard
            } else if text == "(" {
                let mut values = vec![tokens.identifier(names)?];
                loop {
                    match tokens.next()? {
                        Some((_, ",")) => values.push(tokens.identifier(names)?),
                        Some((_, ")")) => break,
                        _ => return Err(error(ErrorKind::Form, Some(&at))),
                    }
                }
                Value::Identifiers(values)
            } else if kind == TokenKind::Identifier {
                *names = work.reserve(*names, 1, work.limits.names, Limit::Names, Some(&at))?;
                Value::Identifier(text)
            } else {
                return Err(error(ErrorKind::Form, Some(&at)));
            };
            tokens.end()?;
            value
        }
        Some(_) => {
            tokens.end()?;
            Value::Marker
        }
    };
    Ok(Attribute {
        name,
        known,
        value,
        location: at,
    })
}
