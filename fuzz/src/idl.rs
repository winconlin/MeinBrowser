//! Source partitioning, progress and token-isolation checks for WebIDL.

use mb_webidl::lexer::{Kind, Lexer};
use mb_webidl::parser::{self, Budget, Document, ErrorKind, Kind as NodeKind, Limits};
use mb_webidl::{index, members, types};

mod arrays;
mod attributes;
mod bigint_literals;
mod collections;
mod context;
mod conversion_model;
mod default_tree;
mod defaults;
mod exposure;
mod float_literals;
mod forwards;
mod global;
mod integer_literals;
mod json;
mod legacy;
mod legacy_names;
mod member_attributes;
mod metadata;
mod numeric;
mod numeric_defaults;
mod numeric_tree;
mod overload_types;
mod overloads;
mod special;
mod string_conversion;
mod string_literals;
mod values;

pub fn webidl(data: &[u8]) {
    if data.len() > crate::MAX_INPUT {
        return;
    }
    let source = String::from_utf8_lossy(data);
    tokens(&source);
    syntax(&source);
    names(&[&source]);
    name_model(data);
    member_model(data);
    type_model(data);
    dictionary_model(data);
    union_model(data);
    values::model(data);
    special::model(data);
    collections::model(data);
    json::model(data);
    arrays::model(data);
    attributes::model(data);
    member_attributes::model(data);
    forwards::model(data);
    context::model(data);
    global::model(data);
    exposure::model(data);
    legacy::model(data);
    legacy_names::model(data);
    metadata::model(data);
    numeric::model(data);
    string_conversion::model(data);
    overloads::model(data);
    overload_types::model(data);
    integer_literals::model(data);
    string_literals::model(data);
    defaults::model(data);
    numeric_defaults::model(data);
    numeric_tree::model(data);
    float_literals::model(data);
    bigint_literals::model(data);
    default_tree::model(data);
    conversion_model::model(data);
}

fn tokens(source: &str) {
    let mut lexer = Lexer::new(source);
    let mut position = 0;
    for _ in 0..=source.chars().count() {
        let token = lexer.next_token();
        assert_eq!(token.span.start, position, "complete source partition");
        assert_eq!(
            source.get(token.span.clone()),
            Some(token.text),
            "UTF-8 boundaries and exact text"
        );
        if token.kind == Kind::End {
            assert_eq!(position, source.len(), "all source consumed");
            assert!(token.text.is_empty());
            assert_eq!(lexer.next_token(), token, "stable EOF");
            assert!(lexer.next().is_none());
            return;
        }
        assert!(token.span.end > position, "token makes progress");
        position = token.span.end;
        if token.kind == Kind::Other {
            assert_eq!(token.text.chars().count(), 1, "one other scalar");
        }
        let mut isolated = Lexer::new(token.text);
        let again = isolated.next_token();
        assert_eq!(again.kind, token.kind, "isolated token kind");
        assert_eq!(
            again.span,
            0..token.text.len(),
            "isolated token consumes its text"
        );
        assert_eq!(again.text, token.text);
        assert_eq!(isolated.next_token().kind, Kind::End);
    }
    panic!("more tokens than source scalars plus EOF");
}

fn syntax(source: &str) {
    let limits = Limits {
        source_bytes: 3 * crate::MAX_INPUT,
        nodes: 8192,
        pending: 8192,
    };
    let budget = Budget::new(50_000);
    match parser::parse_within(source, limits, &budget) {
        Ok(document) => {
            assert_eq!(document.source(), source);
            assert!(document.len() <= limits.nodes);
            assert!(budget.exhausted().is_none());
            tree(&document);
        }
        Err(error) => {
            assert!(source.get(error.span).is_some(), "valid error range");
            if let ErrorKind::Exhausted(reason) = error.kind {
                assert_eq!(budget.exhausted(), Some(reason), "observed host exhaustion");
            }
        }
    }
}

fn tree(document: &Document<'_>) {
    let mut pending = vec![document.root()];
    let mut seen = std::collections::BTreeSet::new();
    let mut tokens = Lexer::new(document.source()).filter(|token| !token.kind.is_trivia());
    assert_eq!(
        document.node(document.root()).expect("root").span,
        0..document.source().len()
    );
    while let Some(id) = pending.pop() {
        assert!(seen.insert(id), "no duplicate or cyclic tree edges");
        let node = document.node(id).expect("valid node id");
        assert!(document.source().get(node.span.clone()).is_some());
        match node.kind {
            NodeKind::Token(kind) => {
                let token = tokens.next().expect("significant token");
                assert_eq!(kind, token.kind);
                assert_eq!(node.span, token.span);
                assert_eq!(document.text(id), Some(token.text));
                assert_eq!(document.children(id).count(), 0);
            }
            NodeKind::Production(_) => {
                for child in document.children(id).rev() {
                    assert!(child > id, "forward arena edges");
                    let child_node = document.node(child).expect("valid child");
                    assert!(
                        node.span.start <= child_node.span.start
                            && child_node.span.end <= node.span.end
                    );
                    pending.push(child);
                }
            }
        }
    }
    assert_eq!(seen.len(), document.len(), "all nodes reachable");
    assert!(tokens.next().is_none(), "every token appears exactly once");
}

// Auch syntaktisch gültige Eingaben dürfen an Namen/Links oder Hostgrenzen
// scheitern. Erfolgreiche Indizes besitzen ausschließlich lokale, gültige IDs.
fn names(sources: &[&str]) {
    let limits = index::Limits {
        sources: 2,
        source_bytes: 3 * crate::MAX_INPUT,
        nodes: 8192,
        records: 1024,
        parser: Limits {
            source_bytes: 3 * crate::MAX_INPUT,
            nodes: 8192,
            pending: 8192,
        },
    };
    let budget = Budget::new(75_000);
    match index::build_within(sources, limits, &budget) {
        Ok(index) => {
            check_index(&index);
            match members::build_within(
                &index,
                members::Limits {
                    records: 1024,
                    visits: 4096,
                },
                &budget,
            ) {
                Ok(model) => {
                    check_members(&index, &model);
                    match types::build_within(
                        &index,
                        &model,
                        types::Limits {
                            source_nodes: 8192,
                            types: 1024,
                            edges: 2048,
                            dictionary_nodes: 1024,
                            dictionary_edges: 4096,
                            union_visits: 8192,
                            union_interfaces: 1024,
                            collection_pairs: 4096,
                            forward_lookups: 4096,
                            legacy_pairs: 4096,
                        },
                        &budget,
                    ) {
                        Ok(types) => {
                            check_types(&index, &model, &types);
                            metadata::raw(&index, sources, &budget);
                            exposure::raw(&index, &model, &types, sources, &budget);
                            overloads::raw(&index, &model, &types, sources, &budget);
                        }
                        Err(error) => {
                            if let Some(at) = error.location {
                                assert!(
                                    sources
                                        .get(at.source)
                                        .and_then(|s| s.get(at.span))
                                        .is_some()
                                );
                            }
                            if let types::ErrorKind::Exhausted(reason) = error.kind {
                                assert_eq!(budget.exhausted(), Some(reason));
                            }
                        }
                    }
                }
                Err(error) => {
                    for location in error.location.iter().chain(error.previous.iter()) {
                        assert!(
                            sources
                                .get(location.source)
                                .and_then(|s| s.get(location.span.clone()))
                                .is_some()
                        );
                    }
                    if let members::ErrorKind::Exhausted(reason) = error.kind {
                        assert_eq!(budget.exhausted(), Some(reason));
                    }
                }
            }
        }
        Err(error) => {
            for location in error.location.iter().chain(error.previous.iter()) {
                assert!(
                    sources
                        .get(location.source)
                        .and_then(|s| s.get(location.span.clone()))
                        .is_some()
                );
            }
            if let index::ErrorKind::Exhausted(reason) = error.kind {
                assert_eq!(budget.exhausted(), Some(reason));
            }
        }
    }
}

fn check_index(index: &index::Index<'_>) {
    let mut fragments = std::collections::BTreeSet::new();
    for (id, definition) in index.definitions() {
        let lookup = if definition.kind == index::DefinitionKind::Mixin {
            index.find_mixin(definition.name)
        } else {
            index.find(definition.name)
        };
        assert_eq!(lookup, Some(id));
        for &fragment_id in &definition.fragments {
            assert!(fragments.insert(fragment_id));
            let fragment = index.fragment(fragment_id).expect("local fragment");
            assert_eq!(fragment.definition, id);
            let document = index
                .document(fragment.location.source)
                .expect("local source");
            assert!(document.node(fragment.body).is_some());
            assert!(document.node(fragment.attributes).is_some());
            assert!(
                document
                    .source()
                    .get(fragment.location.span.clone())
                    .is_some()
            );
            assert_eq!(
                document
                    .node(fragment.location.node.expect("name node"))
                    .expect("local name node")
                    .span,
                fragment.location.span
            );
        }
        let mut parent = definition.parent;
        for _ in 0..index.definitions().len() {
            let Some(id) = parent else {
                break;
            };
            let inherited = index.definition(id).expect("local parent");
            assert_eq!(definition.kind, inherited.kind);
            parent = inherited.parent;
        }
        assert!(parent.is_none(), "acyclic inheritance");
    }
    for reference in index.references() {
        let target = index.definition(reference.target).expect("resolved type");
        assert_eq!(target.name, reference.name);
        assert!(!matches!(
            target.kind,
            index::DefinitionKind::Mixin | index::DefinitionKind::Namespace
        ));
        let fragment = index
            .fragment(reference.fragment)
            .expect("local owning fragment");
        assert_eq!(fragment.location.source, reference.location.source);
        let document = index.document(reference.location.source).unwrap();
        let text = document
            .source()
            .get(reference.location.span.clone())
            .expect("type span");
        assert_eq!(text.strip_prefix('_').unwrap_or(text), reference.name);
    }
    for (id, definition) in index.definitions() {
        let includes: Vec<_> = index
            .includes()
            .iter()
            .filter(|include| include.interface == id)
            .map(|include| include.mixin)
            .collect();
        assert_eq!(definition.mixins, includes);
    }
    for include in index.includes() {
        assert_eq!(
            index.definition(include.interface).expect("host").kind,
            index::DefinitionKind::Interface
        );
        assert_eq!(
            index.definition(include.mixin).expect("mixin").kind,
            index::DefinitionKind::Mixin
        );
    }
}

// Ein unabhängiges, kleines Graphmodell sorgt für gültige Dateien, Partials
// vor der Grunddefinition, Vorwärtsreferenzen und Includes in beiden Dateien.
fn name_model(data: &[u8]) {
    let count = usize::from(data.first().copied().unwrap_or(0) % 16) + 1;
    let byte = |at: usize| data.get(at).copied().unwrap_or(0);
    let mut early = String::from("interface mixin _M0 {}; interface mixin M1 {}; ");
    let mut late = String::new();
    for n in 0..count {
        let target = (n + 1) % count;
        early.push_str(&format!(
            "partial interface _I{n} {{ attribute I{target} value; }}; "
        ));
        if byte(n + 1) & 1 == 0 {
            early.push_str(&format!("I{n} includes M0; "));
        }
        late.push_str(&format!("interface I{n}"));
        if n != 0 {
            late.push_str(&format!(" : _I{}", usize::from(byte(n + 2)) % n));
        }
        late.push_str(" {}; ");
        late.push_str(&format!("_I{n} includes _M1; "));
    }
    let budget = Budget::new(75_000);
    let index = index::build_within(
        &[&early, &late],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &budget,
    )
    .expect("bounded valid model");
    check_index(&index);
    assert_eq!(index.definitions().len(), count + 2);
    assert_eq!(index.references().len(), count);
    for n in 0..count {
        let id = index.find(&format!("I{n}")).unwrap();
        let definition = index.definition(id).unwrap();
        assert_eq!(definition.fragments.len(), 2);
        assert!(index.fragment(definition.fragments[0]).unwrap().partial);
        let expected_parent = if n == 0 {
            None
        } else {
            index.find(&format!("I{}", usize::from(byte(n + 2)) % n))
        };
        assert_eq!(definition.parent, expected_parent);
        let mut expected_mixins = Vec::new();
        if byte(n + 1) & 1 == 0 {
            expected_mixins.push(index.find_mixin("M0").unwrap());
        }
        expected_mixins.push(index.find_mixin("M1").unwrap());
        assert_eq!(definition.mixins, expected_mixins);
        let reference = &index.references()[n];
        assert_eq!(
            reference.target,
            index.find(&format!("I{}", (n + 1) % count)).unwrap()
        );
        assert_eq!(index.fragment(reference.fragment).unwrap().definition, id);
    }
    // Jeder Knoten des erzeugten Vererbungsbaums führt zu I0. Eine neue
    // Kante von I0 zum letzten Knoten muss deshalb immer einen Zyklus bilden.
    let cyclic = late.replacen(
        "interface I0 {};",
        &format!("interface I0 : I{} {{}};", count - 1),
        1,
    );
    let error = index::build_within(
        &[&early, &cyclic],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &Budget::new(75_000),
    )
    .expect_err("one added edge forms a cycle");
    assert_eq!(error.kind, index::ErrorKind::InheritanceCycle);
}

fn check_members(index: &index::Index<'_>, model: &members::Members<'_>) {
    let mut member_count = 0;
    let mut argument_count = 0;
    let mut factory_count = 0;
    let mut value_count = 0;
    for (id, definition) in index.definitions() {
        let args = |signature: &members::Signature| {
            let args = model.arguments(signature).expect("local argument range");
            let mut seen = std::collections::BTreeSet::new();
            for (n, arg) in args.iter().enumerate() {
                assert!(seen.insert(arg.identifier.name));
                let document = index
                    .document(arg.identifier.location.source)
                    .expect("argument source");
                assert!(document.node(arg.ty).is_some());
                assert_eq!(
                    document.node(arg.attributes).unwrap().kind,
                    NodeKind::Production("ExtendedAttributeList")
                );
                let raw = document
                    .source()
                    .get(arg.identifier.location.span.clone())
                    .expect("argument name");
                assert_eq!(raw.strip_prefix('_').unwrap_or(raw), arg.identifier.name);
                if arg.variadic {
                    assert_eq!(n + 1, args.len());
                    assert!(arg.optional);
                    assert!(arg.default.is_none());
                }
                if let Some(default) = arg.default {
                    assert_eq!(
                        document.node(default).unwrap().kind,
                        NodeKind::Production("DefaultValue")
                    );
                }
            }
            args.len()
        };
        for member in model.members(id).expect("local member range") {
            member_count += 1;
            assert!(definition.fragments.contains(&member.fragment));
            let document = index
                .document(member.location.source)
                .expect("member source");
            assert!(
                document
                    .source()
                    .get(member.location.span.clone())
                    .is_some()
            );
            assert_eq!(
                document.node(member.attributes).unwrap().kind,
                NodeKind::Production("ExtendedAttributeList")
            );
            for ty in member.types.iter().flatten() {
                assert!(matches!(
                    document.node(*ty).unwrap().kind,
                    NodeKind::Production("Type" | "TypeWithExtendedAttributes" | "ConstType")
                ));
            }
            if let Some(identifier) = &member.identifier {
                let raw = document
                    .source()
                    .get(identifier.location.span.clone())
                    .expect("member identifier");
                assert_eq!(raw.strip_prefix('_').unwrap_or(raw), identifier.name);
            }
            if let Some(signature) = &member.signature {
                argument_count += args(signature);
            }
        }
        if let Some(callback) = model.callback(id) {
            argument_count += args(callback);
        }
        for factory in model.factories(id).unwrap() {
            factory_count += 1;
            assert_eq!(definition.kind, index::DefinitionKind::Interface);
            assert!(definition.fragments.contains(&factory.fragment));
            assert!(factory.signature.result.is_none());
            let document = index.document(factory.location.source).unwrap();
            assert_eq!(
                document
                    .source()
                    .get(factory.identifier.location.span.clone()),
                Some(factory.identifier.name)
            );
            argument_count += args(&factory.signature);
        }
        let mut values = std::collections::BTreeSet::new();
        for value in model.values(id).expect("local enum range") {
            value_count += 1;
            assert!(values.insert(value.value));
            let document = index.document(value.location.source).unwrap();
            let raw = document
                .source()
                .get(value.location.span.clone())
                .expect("enum span");
            assert_eq!(&raw[1..raw.len() - 1], value.value);
        }
    }
    assert_eq!(member_count, model.len());
    assert_eq!(factory_count, model.factory_count());
    assert_eq!(argument_count, model.argument_count());
    assert_eq!(value_count, model.value_count());
}

// Eigenes Orakel für Member über zwei Quellen. Jede Variante fügt genau
// einen bekannten Fehler in einen sonst gültigen kleinen Entwurf ein.
fn member_model(data: &[u8]) {
    let count = usize::from(data.first().copied().unwrap_or(0) % 7) + 2;
    let mode = data.get(1).copied().unwrap_or(0) % 8;
    let mut early = String::from("dictionary D0 { long root; }; ");
    for n in 1..count {
        early.push_str(&format!(
            "dictionary D{n} : D{} {{ long field{n}; }}; ",
            n - 1
        ));
    }
    early.push_str("enum Mode { \"on\", \"off\" }; interface mixin A { readonly attribute long a; }; partial interface Host { undefined extra(long value); }; Host includes A;");
    let mut late = String::from(
        "interface Host { undefined run(optional long count = 0, DOMString... rest); }; interface mixin B { attribute long b; }; Host includes B;",
    );
    let expected = match mode {
        1 => {
            early = early.replace(&format!("long field{};", count - 1), "long root;");
            Some(members::ErrorKind::DuplicateDictionaryMember)
        }
        2 => {
            late = late.replace("DOMString... rest", "DOMString... _count");
            Some(members::ErrorKind::DuplicateArgument)
        }
        3 => {
            early = early.replace("\"off\"", "\"on\"");
            Some(members::ErrorKind::DuplicateEnumValue)
        }
        4 => {
            early = early.replace("undefined extra", "undefined run");
            Some(members::ErrorKind::CrossFragmentOverload)
        }
        5 => {
            late = late.replace("attribute long b", "attribute long a");
            Some(members::ErrorKind::DuplicateMember)
        }
        6 => {
            late = late.replace("attribute long b", "attribute long _constructor");
            Some(members::ErrorKind::ReservedIdentifier)
        }
        7 => {
            late = late.replace(
                "optional long count = 0, DOMString... rest",
                "long... rest, long count",
            );
            Some(members::ErrorKind::VariadicNotLast)
        }
        _ => None,
    };
    let budget = Budget::new(100_000);
    let index = index::build_within(
        &[&early, &late],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &budget,
    )
    .expect("linked member model");
    let result = members::build_within(
        &index,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &budget,
    );
    match expected {
        Some(kind) => assert_eq!(
            result.expect_err("one known invalid declaration").kind,
            kind
        ),
        None => {
            let model = result.expect("valid member model");
            check_members(&index, &model);
            assert_eq!(model.len(), count + 4);
            assert_eq!(model.argument_count(), 3);
            assert_eq!(model.value_count(), 2);
            let host = model.members(index.find("Host").unwrap()).unwrap();
            assert_eq!(host.len(), 2);
            assert_eq!(host[0].identifier.as_ref().unwrap().name, "extra");
            assert_eq!(host[1].identifier.as_ref().unwrap().name, "run");
            let args = model
                .arguments(host[1].signature.as_ref().unwrap())
                .unwrap();
            assert!(args[0].optional && !args[0].variadic && args[0].default.is_some());
            assert!(args[1].optional && args[1].variadic && args[1].default.is_none());
            assert_eq!(
                model
                    .values(index.find("Mode").unwrap())
                    .unwrap()
                    .iter()
                    .map(|v| v.value)
                    .collect::<Vec<_>>(),
                ["on", "off"]
            );
            for n in 0..count {
                let fields = model
                    .members(index.find(&format!("D{n}")).unwrap())
                    .unwrap();
                assert_eq!(fields.len(), 1);
                assert_eq!(
                    fields[0].identifier.as_ref().unwrap().name,
                    if n == 0 {
                        "root".to_owned()
                    } else {
                        format!("field{n}")
                    }
                );
            }
        }
    }
}

fn check_types(index: &index::Index<'_>, model: &members::Members<'_>, types: &types::Types) {
    legacy::metadata(index, model, types);
    legacy_names::metadata(index, model, types);
    for (id, ty) in types.iter() {
        let document = index.document(ty.location.source).expect("type source");
        assert!(document.source().get(ty.location.span.clone()).is_some());
        assert!(
            document
                .node(ty.location.node.expect("type node"))
                .is_some()
        );
        let children = types.children(id).expect("local child range");
        for &child in children {
            assert!(child < id);
            assert!(types.get(child).is_some());
        }
        match ty.kind {
            types::Kind::Atom(_) | types::Kind::Named(_) => assert!(children.is_empty()),
            types::Kind::Union => assert!(children.len() >= 2),
            _ => assert_eq!(children.len(), 1),
        }
        if let types::Kind::Named(target) = ty.kind {
            assert!(index.definition(target).is_some());
        }
        if let types::Kind::Annotated { attributes } = ty.kind {
            assert_eq!(
                document.node(attributes).unwrap().kind,
                NodeKind::Production("ExtendedAttributeList")
            );
        }
        assert!(types.category(id).is_some());
        assert!(types.is_json(id).is_some());
    }
    for (id, definition) in index.definitions() {
        if definition.kind == index::DefinitionKind::Typedef {
            assert!(types.typedef(id).is_some());
        }
        let check_signature = |signature: &members::Signature, source| {
            if let Some(result) = signature.result {
                assert!(types.at(source, result).is_some());
            }
            for arg in model.arguments(signature).unwrap() {
                assert!(types.at(arg.identifier.location.source, arg.ty).is_some());
            }
        };
        for member in model.members(id).unwrap() {
            for &node in member.types.iter().flatten() {
                assert!(types.at(member.location.source, node).is_some());
            }
            if let Some(signature) = &member.signature {
                check_signature(signature, member.location.source);
            }
        }
        if let Some(signature) = model.callback(id) {
            check_signature(signature, definition.location.source);
        }
        for factory in model.factories(id).unwrap() {
            check_signature(&factory.signature, factory.location.source);
        }
    }
}

// Typformen und Fehler werden aus einem eigenen kleinen Schema abgeleitet.
// Die erwartete verschachtelte Form wird nicht mit dem Typaufbau berechnet.
fn type_model(data: &[u8]) {
    let depth = usize::from(data.first().copied().unwrap_or(0) % 8);
    let mode = data.get(1).copied().unwrap_or(0) % 8;
    let mut early = String::from(
        "typedef unsigned long Count; dictionary Options { long n; }; interface Item {}; ",
    );
    let shape = format!(
        "[Tag] FrozenArray<{}Count{}>",
        "sequence<".repeat(depth),
        ">".repeat(depth)
    );
    let mut late = format!(
        "typedef {shape} Container; interface Host {{ readonly attribute Container values; undefined run(optional Count n = 0); }};"
    );
    let expected = match mode {
        1 => {
            late = late.replace(&shape, "sequence<Count>");
            Some(types::ErrorKind::AttributeType)
        }
        2 => {
            early.push_str("typedef long? Base; ");
            late = late.replace(&shape, "Base?");
            Some(types::ErrorKind::NullableType)
        }
        3 => {
            late = late.replace(&shape, "(long? or DOMString?)");
            Some(types::ErrorKind::UnionType)
        }
        4 => {
            early.push_str("typedef DOMString Text; ");
            late = late.replace("undefined run", "const Text invalid = 1; undefined run");
            Some(types::ErrorKind::ConstantType)
        }
        5 => {
            late = late.replace("optional Count n = 0", "Options? value");
            Some(types::ErrorKind::NullableDictionary)
        }
        6 => {
            late = late
                .replace(&shape, "Promise<Count>")
                .replace("readonly attribute", "attribute");
            Some(types::ErrorKind::AttributePromiseReadonly)
        }
        7 => {
            early.push_str("typedef any Anything; ");
            late = late.replace(&shape, "(Anything or DOMString)");
            Some(types::ErrorKind::UnionType)
        }
        _ => None,
    };
    let budget = Budget::new(100_000);
    let index = index::build_within(
        &[&early, &late],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &budget,
    )
    .expect("linked type model");
    let members = members::build_within(
        &index,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &budget,
    )
    .expect("valid member model");
    let result = types::build_within(
        &index,
        &members,
        types::Limits {
            source_nodes: 8192,
            types: 1024,
            edges: 2048,
            dictionary_nodes: 1024,
            dictionary_edges: 4096,
            union_visits: 8192,
            union_interfaces: 1024,
            collection_pairs: 4096,
            forward_lookups: 4096,
            legacy_pairs: 4096,
        },
        &budget,
    );
    if let Some(kind) = expected {
        assert_eq!(result.expect_err("one known invalid type").kind, kind);
    } else {
        let types = result.expect("valid bounded type graph");
        check_types(&index, &members, &types);
        let mut node = types.typedef(index.find("Container").unwrap()).unwrap();
        assert!(matches!(
            types.get(node).unwrap().kind,
            types::Kind::Annotated { .. }
        ));
        node = types.children(node).unwrap()[0];
        assert_eq!(
            types.get(node).unwrap().kind,
            types::Kind::Generic(types::Generic::FrozenArray)
        );
        node = types.children(node).unwrap()[0];
        for _ in 0..depth {
            assert_eq!(
                types.get(node).unwrap().kind,
                types::Kind::Generic(types::Generic::Sequence)
            );
            node = types.children(node).unwrap()[0];
        }
        assert_eq!(
            types.get(node).unwrap().kind,
            types::Kind::Named(index.find("Count").unwrap())
        );
        assert_eq!(types.category(node), Some(types::Category::Primitive));
        let primitive = types.typedef(index.find("Count").unwrap()).unwrap();
        assert_eq!(
            types.get(primitive).unwrap().kind,
            types::Kind::Atom(types::Atom::Primitive(types::Primitive::UnsignedLong))
        );
    }
}

// Unabhängiges Orakel: kleiner Dictionary-Graph, dessen transitive Hülle
// mit einer booleschen Matrix berechnet wird. Die Implementierung verwendet
// stattdessen einen impliziten Typ-/Dictionary-Graphen mit Tiefensuche.
fn dictionary_model(data: &[u8]) {
    let count = usize::from(data.first().copied().unwrap_or(0) % 8) + 1;
    let byte = |at| data.get(at).copied().unwrap_or(0);
    let mut reach = [[false; 8]; 8];
    let mut early = String::new();
    let mut late = String::new();
    let mut frozen_use = false;
    for (n, row) in reach.iter_mut().enumerate().take(count) {
        let target = usize::from(byte(n + 2)) % count;
        let wrapper = byte(n + 1) % 8;
        frozen_use |= wrapper == 2;
        let name = format!("D{target}");
        let ty = match wrapper {
            0 => name,
            1 => format!("sequence<{name}>"),
            2 => format!("FrozenArray<{name}>"),
            3 => format!("record<DOMString,{name}>"),
            4 => format!("({name} or DOMString)"),
            5 => format!("sequence<{name}>?"),
            6 => format!("Promise<{name}>"),
            _ => format!("async_sequence<{name}>"),
        };
        early.push_str(&format!("partial dictionary D{n} {{ Ref{n} field{n}; }}; "));
        late.push_str(&format!("dictionary D{n}"));
        if n != 0 && byte(n + 10) & 1 != 0 {
            let parent = usize::from(byte(n + 11)) % n;
            late.push_str(&format!(" : D{parent}"));
            row[parent] = true;
        }
        late.push_str(&format!(" {{}}; typedef [Opaque] {ty} Ref{n}; "));
        if wrapper < 6 {
            row[target] = true;
        }
    }
    for via in 0..count {
        for from in 0..count {
            for to in 0..count {
                reach[from][to] |= reach[from][via] && reach[via][to];
            }
        }
    }
    let expected_cycle = reach.iter().enumerate().take(count).any(|(n, row)| row[n]);
    let budget = Budget::new(100_000);
    let index = index::build_within(
        &[&early, &late],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &budget,
    )
    .expect("linked dictionary model");
    let members = members::build_within(
        &index,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &budget,
    )
    .expect("valid dictionary member names");
    let result = types::build_within(
        &index,
        &members,
        types::Limits {
            source_nodes: 8192,
            types: 1024,
            edges: 2048,
            dictionary_nodes: 16,
            dictionary_edges: 512,
            union_visits: 8192,
            union_interfaces: 1024,
            collection_pairs: 4096,
            forward_lookups: 4096,
            legacy_pairs: 4096,
        },
        &budget,
    );
    if expected_cycle {
        let error = result.expect_err("independent reachability found a cycle");
        assert_eq!(error.kind, types::ErrorKind::DictionaryCycle);
        let at = error.location.expect("field on the cycle");
        assert_eq!(at.source, 0, "all model fields occur in the partial source");
        let text = early.get(at.span).expect("valid field range");
        assert!(text.starts_with("field"));
    } else if frozen_use {
        assert_eq!(result.unwrap_err().kind, types::ErrorKind::FrozenArrayUse);
    } else {
        let types = result.expect("acyclic dictionary model");
        check_types(&index, &members, &types);
    }
}

// Independent oracle: the table is transcribed into rows; at most six
// generated leaves are compared pairwise. The implementation uses class
// masks, a transparent graph and inheritance intervals instead.
fn union_model(data: &[u8]) {
    const ALLOWED: [&str; 12] = [
        "011111111011",
        "101111111111",
        "110111111111",
        "111011111111",
        "111101111111",
        "111110100000",
        "111111011111",
        "111110111111",
        "111110110111",
        "011110111011",
        "111110111100",
        "111110111100",
    ];
    let count = usize::from(data.first().copied().unwrap_or(0) % 5) + 2;
    let byte = |at| data.get(at).copied().unwrap_or(0);
    let mut early = String::from(
        "interface A {}; interface B : A {}; interface C : A {}; interface Other {}; dictionary D {}; callback F = undefined (); [LegacyTreatNonObjectAsNull] callback Legacy = undefined (); callback interface Handler { undefined handle(); }; enum State { \"on\" }; ",
    );
    let mut leaves = Vec::new();
    for n in 0..count {
        let class = usize::from(byte(n * 2 + 1) % 13);
        let flavor = usize::from(byte(n * 2 + 2) % 8);
        let text = match class {
            0 => "undefined",
            1 => "boolean",
            2 => {
                if flavor & 1 == 0 {
                    "long"
                } else {
                    "double"
                }
            }
            3 => "bigint",
            4 => ["DOMString", "State", "USVString"][flavor % 3],
            5 => "object",
            6 => "symbol",
            7 => [
                "A",
                "B",
                "C",
                "Other",
                "ArrayBuffer",
                "DataView",
                "Uint8Array",
                "Float32Array",
            ][flavor],
            8 => {
                if flavor & 1 == 0 {
                    "F"
                } else {
                    "Legacy"
                }
            }
            9 => ["D", "record<DOMString,long>", "Handler"][flavor % 3],
            10 => "async_sequence<long>",
            11 => {
                if flavor & 1 == 0 {
                    "sequence<long>"
                } else {
                    "FrozenArray<DOMString>"
                }
            }
            _ => "ObservableArray<long>",
        };
        early.push_str(&format!("typedef [Alias] {text} Leaf{n}; "));
        leaves.push((class, flavor));
    }
    let mut expected = true;
    for (i, &(a, av)) in leaves.iter().enumerate() {
        for &(b, bv) in &leaves[i + 1..] {
            let mut pair = a < 12 && b < 12 && ALLOWED[a].as_bytes()[b] == b'1';
            if a == 7 && b == 7 {
                pair &= if av < 4 && bv < 4 {
                    av != bv && !matches!((av, bv), (0, 1) | (1, 0) | (0, 2) | (2, 0))
                } else if av >= 4 && bv >= 4 {
                    av != bv
                } else {
                    true
                };
            }
            if (a == 8 && av & 1 != 0 && b == 9) || (b == 8 && bv & 1 != 0 && a == 9) {
                pair = false;
            }
            expected &= pair;
        }
    }
    let mut late = String::from("typedef [Outer] ");
    for n in 0..count - 1 {
        late.push_str(&format!("(Leaf{n} or "));
    }
    late.push_str(&format!("Leaf{}", count - 1));
    late.push_str(&")".repeat(count - 1));
    late.push_str(" Choice;");
    let budget = Budget::new(100_000);
    let index = index::build_within(
        &[&early, &late],
        index::Limits {
            sources: 2,
            source_bytes: 8192,
            nodes: 8192,
            records: 1024,
            parser: Limits {
                source_bytes: 8192,
                nodes: 8192,
                pending: 8192,
            },
        },
        &budget,
    )
    .expect("linked union model");
    let members = members::build_within(
        &index,
        members::Limits {
            records: 1024,
            visits: 4096,
        },
        &budget,
    )
    .expect("valid union-model members");
    let result = types::build_within(
        &index,
        &members,
        types::Limits {
            source_nodes: 8192,
            types: 1024,
            edges: 2048,
            dictionary_nodes: 16,
            dictionary_edges: 512,
            union_visits: 8192,
            union_interfaces: 16,
            collection_pairs: 4096,
            forward_lookups: 4096,
            legacy_pairs: 4096,
        },
        &budget,
    );
    if expected {
        check_types(
            &index,
            &members,
            &result.expect("independently distinguishable union"),
        );
    } else {
        assert_eq!(
            result.expect_err("independently ambiguous union").kind,
            types::ErrorKind::IndistinguishableUnion
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_name_graphs_have_independent_link_expectations() {
        for count in 0..16 {
            for control in [0, 1, 2, 127, 255] {
                let mut data = vec![control; 20];
                data[0] = count;
                name_model(&data);
            }
        }
        for source in [
            "interface A : B {}; interface B : A {};",
            "typedef sequence<T> T;",
            "partial interface Missing {};",
            "interface X {}; dictionary X {};",
            "interface X { attribute Missing value; };",
            "interface X {}; X includes Missing;",
        ] {
            names(&[source]);
        }
    }

    #[test]
    fn generated_member_models_cover_valid_graphs_and_seven_independent_errors() {
        for count in 0..7 {
            for mode in 0..8 {
                member_model(&[count, mode]);
            }
        }
    }

    #[test]
    fn generated_type_models_have_independent_shapes_and_invalid_type_expectations() {
        for depth in 0..8 {
            for mode in 0..8 {
                type_model(&[depth, mode]);
            }
        }
    }

    #[test]
    fn dictionary_model_checks_all_wrappers_and_varied_inheritance_graphs() {
        for count in 0..8 {
            for control in 0..32 {
                let mut data = vec![control; 24];
                data[0] = count;
                dictionary_model(&data);
                for (n, byte) in data.iter_mut().enumerate().skip(1) {
                    *byte = control.wrapping_add(n as u8 * 7);
                }
                dictionary_model(&data);
            }
        }
    }

    #[test]
    fn union_model_checks_category_pairs_flags_and_nominal_interface_identity() {
        for a in 0..13 {
            for b in 0..13 {
                for flavor in 0..8 {
                    union_model(&[0, a, flavor, b, 7 - flavor]);
                }
            }
        }
        for n in 0u8..64 {
            let data: Vec<u8> = (0..20).map(|at| n.wrapping_add(at * 13)).collect();
            union_model(&data);
        }
    }

    #[test]
    fn scalar_boundaries_lossy_bytes_and_input_limit_reach_the_harness() {
        for bytes in [
            b"".as_slice(),
            &[0xff, 0, 0xc0, 0xaf],
            "é🦀\u{feff}".as_bytes(),
            b"/*x/*x",
            b"\"x\\\"y\"",
        ] {
            webidl(bytes);
        }
        webidl(&vec![0xff; crate::MAX_INPUT]);
        webidl(&vec![0xff; crate::MAX_INPUT + 1]);
    }

    #[test]
    fn syntax_trees_and_bounded_failures_reach_the_harness() {
        for source in [
            "",
            "interface X { attribute long n; };",
            "[A=(B,C)] typedef (long or DOMString) X;",
            "partial interface X { constructor(); };",
            "enum X { \"é🦀\" };",
            "typedef sequence<> X;",
        ] {
            webidl(source.as_bytes());
        }
        let deep = format!(
            "typedef {}long{} T;",
            "sequence<".repeat(200),
            ">".repeat(200)
        );
        webidl(deep.as_bytes());
        let members = format!("interface X {{ {} }};", "attribute long n;".repeat(200));
        webidl(members.as_bytes());
    }
}
