//! Entwicklungswerkzeug, kein Loader für Webinhalte oder Binding-Generator.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

use mb_webidl::index::{self, Error, Limits};
use mb_webidl::{exposure, members, metadata, overloads, types};

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("webidl-check: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let limits = Limits::default();
    let options = options(args, limits.sources)?;
    if options.help {
        println!(
            "Aufruf: cargo run -p webidl-check -- [--exposure] [--attributes] [--overloads | --overload-types] [--] DATEI.idl [WEITERE.idl ...]\nPrüft Syntax, Namen, Verweise, Vererbung, Dictionary-Typzyklen, Union-Unterscheidbarkeit, Konstanten-/Defaultwerte, Spezialoperationen/Stringifier, Collection-Deklarationen, toJSON/JSON-Typen, Array-Verwendungen, fünf standardisierte Typattribute, vier Memberattribute, PutForwards-Ziele/-Zyklen, Kontextattribute, Global, sieben Legacy-Attribute einschließlich Unforgeable-Vererbung/Namespace-Zielen sowie typisierte LegacyFactoryFunction-Signaturen, LegacyWindowAlias-Namen und erste Member-/Typregeln.\n--exposure prüft zusätzlich Exposed-Pflicht, globale Namen, Teilmengen, Mixin-Host-Schnittmengen und WindowAlias-Exposure. Dafür alle benötigten Definitionen samt globalen Interfaces gemeinsam angeben.\n--overloads baut zusätzlich kompakte Overload-Gruppen und den Anzahlauswahlplan auf; prüft Promise-Rückgabekonsistenz und Mehrdeutigkeit bei null Argumenten. Keine vollständige Overload-Unterscheidbarkeit oder JS-Wertauswahl/-Konvertierung.\n--attributes aktiviert --exposure, erfasst die Metadaten der 25 WebIDL-Standardattribute und verweigert unbekannte Attributnamen. Kein Binding-Generator und keine Runtime-Freigabe.\n--overload-types aktiviert den Katalog und die strukturellen Overload-Typregeln, aber keine JS-Wertkonvertierung.\nOhne --exposure bleiben kleine Teildefinitionen möglich; Exposed wird nicht geprüft.\nKein vollständiger WebIDL-Validator; erzeugt keine Bindings."
        );
        return Ok(());
    }
    let paths = options.paths;
    let mut sources = Vec::new();
    let mut remaining = limits.source_bytes;
    for path in &paths {
        let maximum = remaining.min(limits.parser.source_bytes);
        let source = read(Path::new(path), maximum)
            .map_err(|e| format!("{}: {e}", Path::new(path).display()))?;
        remaining -= source.len();
        sources.push(source);
    }
    let borrowed: Vec<_> = sources.iter().map(String::as_str).collect();
    let budget = index::Budget::new(
        index::DEFAULT_STEPS
            + members::DEFAULT_STEPS
            + types::DEFAULT_STEPS
            + if options.exposure {
                exposure::DEFAULT_STEPS
            } else {
                0
            }
            + if options.overloads {
                overloads::DEFAULT_STEPS
            } else {
                0
            }
            + if options.overload_types {
                overloads::validation::DEFAULT_STEPS
            } else {
                0
            }
            + if options.attributes {
                metadata::DEFAULT_STEPS
            } else {
                0
            },
    );
    let index = index::build_within(&borrowed, limits, &budget)
        .map_err(|error| diagnostic(&paths, &sources, &error))?;
    let members =
        members::build_within(&index, members::Limits::default(), &budget).map_err(|error| {
            positioned_error(
                &paths,
                &sources,
                &error.kind,
                error.location.as_ref(),
                error.previous.as_ref(),
            )
        })?;
    let types = types::build_within(&index, &members, types::Limits::default(), &budget).map_err(
        |error| positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
    )?;
    if options.exposure {
        exposure::build_within(
            &index,
            &members,
            &types,
            exposure::Limits::default(),
            &budget,
        )
        .map_err(|error| {
            positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None)
        })?;
    }
    let attributes = if options.attributes {
        let model = metadata::collect_within(&index, metadata::Limits::default(), &budget)
            .map_err(|e| positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None))?;
        model
            .require_known()
            .map_err(|e| positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None))?;
        Some(model)
    } else {
        None
    };
    let overloads = if options.overloads {
        Some(
            overloads::build_within(
                &index,
                &members,
                &types,
                overloads::Limits::default(),
                &budget,
            )
            .map_err(|error| {
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None)
            })?,
        )
    } else {
        None
    };
    if options.overload_types {
        overloads::validation::build_within(
            &index,
            &types,
            overloads.as_ref().expect("Katalog"),
            overloads::validation::Limits::default(),
            &budget,
        )
        .map_err(|e| positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None))?;
    }
    let fragments: usize = index
        .definitions()
        .map(|(_, definition)| definition.fragments.len())
        .sum();
    println!(
        "{} Quellen, {} Definitionen, {} Fragmente, {} Typverweise, {} Includes aufgelöst.",
        index.sources(),
        index.definitions().len(),
        fragments,
        index.references().len(),
        index.includes().len()
    );
    println!(
        "{} Member, {} Argumente, {} Enumwerte erfasst und auf die unterstützten Namensregeln geprüft.",
        members.len(),
        members.argument_count(),
        members.value_count()
    );
    if members.factory_count() != 0 {
        println!(
            "{} typisierte Factory-Funktionssignaturen erfasst; keine Konstruktor-Runtime erzeugt.",
            members.factory_count()
        );
    }
    println!(
        "{} Typknoten und {} Kanten aufgebaut. Vollständige Typ-/Wertprüfung, weitere Extended-Attribute-Regeln und Bindings fehlen weiterhin.",
        types.len(),
        types.edge_count()
    );
    if options.exposure {
        println!(
            "Exposed-Deklarationen und Mixin-Host-Schnittmengen geprüft; keine Realm-/Binding-Freigabe."
        );
    } else {
        println!(
            "Exposed nicht geprüft; für vollständige Exposure-Deklarationen --exposure verwenden."
        );
    }
    if let Some(overloads) = overloads {
        println!(
            "{} Overload-Gruppen, {} Callables, {} Originalargumente erfasst; Promise-/Nullargumentregeln geprüft. Typauflösung und JS-Konvertierung fehlen weiterhin.",
            overloads.group_count(),
            overloads.callable_count(),
            overloads.argument_count()
        );
    }
    if options.overload_types {
        println!(
            "Overload-Unterscheidungsindizes, gleiche Typ-/Optionalitätspräfixe und bigint/Zahlen-Regel geprüft; keine JS-Wertauswahl/-Konvertierung."
        );
    }
    if let Some(attributes) = attributes {
        println!(
            "{} Attributlisten mit {} bekannten Attributen erfasst; Anbringung und Exposure geprüft. Kein Binding-Generator und keine Runtime-Freigabe.",
            attributes.lists().len(),
            attributes.attribute_count()
        );
    }
    Ok(())
}

#[derive(Debug)]
struct Options {
    paths: Vec<OsString>,
    exposure: bool,
    overloads: bool,
    attributes: bool,
    overload_types: bool,
    help: bool,
}
fn options(args: impl Iterator<Item = OsString>, maximum: usize) -> Result<Options, String> {
    let mut result = Options {
        paths: Vec::new(),
        exposure: false,
        overloads: false,
        attributes: false,
        overload_types: false,
        help: false,
    };
    let mut positional = false;
    for arg in args {
        if !positional {
            if arg == "--" {
                positional = true;
                continue;
            }
            if arg == "--exposure" {
                result.exposure = true;
                continue;
            }
            if arg == "--overloads" {
                result.overloads = true;
                continue;
            }
            if arg == "--overload-types" {
                result.overload_types = true;
                result.overloads = true;
                continue;
            }
            if arg == "--attributes" {
                result.attributes = true;
                result.exposure = true;
                continue;
            }
            if arg == "--help" || arg == "-h" {
                result.help = true;
                return Ok(result);
            }
            if arg.to_string_lossy().starts_with('-') {
                return Err(format!(
                    "unbekannte Option: {}; Hilfe mit --help",
                    arg.to_string_lossy()
                ));
            }
        }
        if result.paths.len() >= maximum {
            return Err("zu viele Quelldateien".into());
        }
        result.paths.push(arg);
    }
    if result.paths.is_empty() {
        return Err("mindestens eine IDL-Datei angeben; Hilfe mit --help".into());
    }
    Ok(result)
}

fn read(path: &Path, maximum: usize) -> io::Result<String> {
    let file = File::open(path)?;
    read_bounded(file, maximum)
}

fn read_bounded(reader: impl Read, maximum: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.take(maximum as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(io::Error::other("Quelltextlimit überschritten"));
    }
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Quelle ist kein UTF-8"))
}

fn diagnostic(paths: &[OsString], sources: &[String], error: &Error) -> String {
    positioned_error(
        paths,
        sources,
        &error.kind,
        error.location.as_ref(),
        error.previous.as_ref(),
    )
}

fn positioned_error(
    paths: &[OsString],
    sources: &[String],
    kind: &impl std::fmt::Debug,
    location: Option<&index::Location>,
    previous: Option<&index::Location>,
) -> String {
    let position = |at: &index::Location| {
        let before = &sources[at.source][..at.span.start];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        format!("{}:{line}:{column}", Path::new(&paths[at.source]).display())
    };
    let mut message = match location {
        Some(at) => format!("{}: {kind:?}", position(at)),
        None => format!("{kind:?}"),
    };
    if let Some(previous) = previous {
        message.push_str(&format!(" (erste Deklaration: {})", position(previous)));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overload_types_option_implies_catalog_and_preserves_literal_paths() {
        let o = options(
            ["--overload-types", "--exposure", "--", "--overload-types"]
                .into_iter()
                .map(Into::into),
            1,
        )
        .unwrap();
        assert!(o.overloads && o.overload_types && o.exposure);
        assert_eq!(o.paths, [OsString::from("--overload-types")]);
        assert!(
            !options(["--overloads", "api.idl"].into_iter().map(Into::into), 1)
                .unwrap()
                .overload_types
        );
        assert!(options(["--overload-types"].into_iter().map(Into::into), 1).is_err());
    }
    #[test]
    fn overload_type_diagnostics_include_width_index_and_original_source() {
        use overloads::validation as v;
        for (base, api, token, expected) in [
            (
                "typedef long Count;",
                "interface I { undefined run(Count x); undefined run(double bad); };",
                "undefined run(double",
                v::ErrorKind::Indistinguishable { arity: 1 },
            ),
            (
                "typedef long Count;",
                "interface I { undefined run(Count x,long y); undefined run(double bad,DOMString y); };",
                "bad",
                v::ErrorKind::PrefixType {
                    arity: 2,
                    argument: 0,
                },
            ),
            (
                "typedef bigint Big;",
                "interface I { undefined run(Big x); undefined run(long bad); };",
                "bad",
                v::ErrorKind::BigIntNumeric {
                    arity: 1,
                    argument: 0,
                },
            ),
        ] {
            let paths = ["base.idl".into(), "api.idl".into()];
            let sources = [base.to_owned(), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let t = types::build(&i, &m).unwrap();
            let c = overloads::build(&i, &m, &t).unwrap();
            let e = v::build(&i, &t, &c).unwrap_err();
            assert_eq!(e.kind, expected);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                format!("api.idl:1:{}: {expected:?}", api.find(token).unwrap() + 1)
            );
        }
    }

    #[test]
    fn attributes_option_requires_exposure_and_preserves_literal_paths() {
        let o = options(
            ["--attributes", "--overloads", "--", "--attributes"]
                .into_iter()
                .map(Into::into),
            1,
        )
        .unwrap();
        assert!(o.attributes && o.exposure && o.overloads);
        assert_eq!(o.paths, [OsString::from("--attributes")]);
        assert!(
            !options(["api.idl"].into_iter().map(Into::into), 1)
                .unwrap()
                .attributes
        );
        assert!(options(["--attributes"].into_iter().map(Into::into), 1).is_err());
    }
    #[test]
    fn unknown_attribute_diagnostic_keeps_cross_file_original_position() {
        let paths = ["global.idl".into(), "api.idl".into()];
        let sources = [
            "[Global=Window,Exposed=*] interface Scope {};".to_owned(),
            "/*🦀*/ [Exposed=Window,Custom=(Clamp)] interface I {};".to_owned(),
        ];
        let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let model = metadata::collect(&i).unwrap();
        let e = model.require_known().unwrap_err();
        assert_eq!(
            positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
            "api.idl:1:23: UnknownAttribute"
        );
    }
    #[test]
    fn overload_option_is_explicit_composable_and_preserves_literal_paths() {
        let o = options(
            ["--overloads", "--exposure", "--", "--overloads"]
                .into_iter()
                .map(Into::into),
            1,
        )
        .unwrap();
        assert!(o.overloads && o.exposure);
        assert_eq!(o.paths, [OsString::from("--overloads")]);
        assert!(
            !options(["api.idl"].into_iter().map(Into::into), 1)
                .unwrap()
                .overloads
        );
        assert!(options(["--overloads"].into_iter().map(Into::into), 1).is_err());
    }
    #[test]
    fn overload_diagnostics_keep_cross_file_callable_positions() {
        for (base, api, token, kind) in [
            (
                "typedef Promise<long> P;",
                "interface I { P run(long x); undefined run(DOMString x); };",
                "undefined",
                overloads::ErrorKind::PromiseReturn,
            ),
            (
                "typedef long Count;",
                "interface I { undefined run(optional Count x); undefined run(); };",
                "undefined run();",
                overloads::ErrorKind::ZeroArityAmbiguity,
            ),
        ] {
            let paths = ["base.idl".into(), "api.idl".into()];
            let sources = [base.to_owned(), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let t = types::build(&i, &m).unwrap();
            let e = overloads::build(&i, &m, &t).unwrap_err();
            assert_eq!(e.kind, kind);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1)
            );
        }
    }
    #[test]
    fn factory_reference_and_collision_diagnostics_keep_original_rhs_columns() {
        let paths = ["base.idl".into(), "api.idl".into()];
        let sources = [
            "interface Create {};".to_owned(),
            "[LegacyFactoryFunction=Create()] interface I {};".to_owned(),
        ];
        let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let m = members::build(&i).unwrap();
        let e = types::build(&i, &m).unwrap_err();
        assert_eq!(e.kind, types::ErrorKind::LegacyNameCollision);
        assert_eq!(
            positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
            format!(
                "api.idl:1:{}: LegacyNameCollision",
                sources[1].find("Create").unwrap() + 1
            )
        );
        let sources = [
            "interface Value {};".to_owned(),
            "[LegacyFactoryFunction=Make(Missing value)] interface I {};".to_owned(),
        ];
        let e = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_err();
        assert_eq!(e.kind, index::ErrorKind::UnknownType);
        assert_eq!(
            diagnostic(&paths, &sources, &e),
            format!(
                "api.idl:1:{}: UnknownType",
                sources[1].find("Missing").unwrap() + 1
            )
        );
    }
    #[test]
    fn window_alias_exposure_diagnostic_points_to_the_original_alias_identifier() {
        let paths = ["globals.idl".into(), "api.idl".into()];
        let sources = [
            "[Global=(Window,Worker),Exposed=*] interface Scope {};".to_owned(),
            "[Exposed=Worker,LegacyWindowAlias=Other] interface I {};".to_owned(),
        ];
        let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let m = members::build(&i).unwrap();
        let t = types::build(&i, &m).unwrap();
        let e = exposure::build(&i, &m, &t).unwrap_err();
        assert_eq!(e.kind, exposure::ErrorKind::WindowAlias);
        assert_eq!(
            positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
            format!(
                "api.idl:1:{}: WindowAlias",
                sources[1].find("Other").unwrap() + 1
            )
        );
    }
    #[test]
    fn legacy_diagnostics_keep_missing_getter_namespace_and_mixin_shadow_positions() {
        for (base, api, token, kind) in [
            (
                "interface I {};",
                "[LegacyOverrideBuiltIns] partial interface I {};",
                "LegacyOverrideBuiltIns",
                types::ErrorKind::LegacyGetter,
            ),
            (
                "namespace NS {};",
                "[LegacyNamespace=Missing] interface I {};",
                "LegacyNamespace",
                types::ErrorKind::LegacyNamespaceTarget,
            ),
            (
                "interface A { [LegacyUnforgeable] attribute long value; }; interface B : A {}; B includes M;",
                "interface mixin M { undefined value(); };",
                "value",
                types::ErrorKind::LegacyShadow,
            ),
        ] {
            let paths = ["base.idl".into(), "api.idl".into()];
            let sources = [base.to_owned(), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let e = types::build(&i, &m).unwrap_err();
            assert_eq!(e.kind, kind);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1)
            );
        }
    }

    #[test]
    fn exposure_option_is_explicit_and_double_dash_preserves_literal_paths() {
        let o = options(
            ["api.idl", "--exposure", "--", "--exposure"]
                .into_iter()
                .map(Into::into),
            2,
        )
        .unwrap();
        assert!(o.exposure);
        assert_eq!(
            o.paths,
            [OsString::from("api.idl"), OsString::from("--exposure")]
        );
        assert!(
            !options(["api.idl"].into_iter().map(Into::into), 1)
                .unwrap()
                .exposure
        );
    }
    #[test]
    fn options_reject_missing_files_unknown_flags_and_source_overflow() {
        assert!(options(["--exposure"].into_iter().map(Into::into), 1).is_err());
        assert!(
            options(["--unknown"].into_iter().map(Into::into), 1)
                .unwrap_err()
                .contains("unbekannte Option")
        );
        assert!(options(["a", "b"].into_iter().map(Into::into), 1).is_err());
        assert!(
            options(["--help"].into_iter().map(Into::into), 1)
                .unwrap()
                .help
        );
    }
    #[test]
    fn exposure_errors_report_cross_file_unknown_names_subsets_and_overloads() {
        let globals = "[Global=Window,Exposed=*] interface Win {}; [Global=Worker,Exposed=*] interface Work {};";
        for (base, api, token, kind) in [
            (
                "",
                "[Exposed=Unknown] interface I {};",
                "Exposed",
                exposure::ErrorKind::UnknownGlobal,
            ),
            (
                "[Exposed=Window] interface I {};",
                "[Exposed=Worker] partial interface I {};",
                "Exposed",
                exposure::ErrorKind::Subset,
            ),
            (
                "[Exposed=*] namespace N { undefined run(long value); };",
                "[Exposed=Window] partial namespace N { undefined run(DOMString value); };",
                "run",
                exposure::ErrorKind::Overload,
            ),
        ] {
            let paths = ["base.idl".into(), "api.idl".into()];
            let sources = [format!("{globals}{base}"), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let t = types::build(&i, &m).unwrap();
            let error = exposure::build(&i, &m, &t).unwrap_err();
            assert_eq!(error.kind, kind);
            assert_eq!(
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
                format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1)
            );
        }
    }

    #[test]
    fn bounded_reader_checks_actual_bytes_and_utf8() {
        assert_eq!(read_bounded("é".as_bytes(), 2).unwrap(), "é");
        assert!(read_bounded("é".as_bytes(), 1).is_err());
        assert!(read_bounded([0xff].as_slice(), 1).is_err());
        assert_eq!(read_bounded([].as_slice(), 0).unwrap(), "");
        assert!(read_bounded(b"x".as_slice(), 0).is_err());
    }

    #[test]
    fn duplicate_diagnostics_keep_both_files_and_count_unicode_columns() {
        let paths = ["one.idl".into(), "two.idl".into()];
        let sources = [
            "interface X {};".to_owned(),
            "/*🦀*/\n  interface X {};".to_owned(),
        ];
        let error =
            index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_err();
        assert_eq!(
            diagnostic(&paths, &sources, &error),
            "two.idl:2:13: DuplicateDefinition (erste Deklaration: one.idl:1:11)"
        );
        let sources = [
            "interface X {};".to_owned(),
            "/*🦀*/ interface X {};".to_owned(),
        ];
        let error =
            index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_err();
        assert!(diagnostic(&paths, &sources, &error).starts_with("two.idl:1:17:"));
    }
    #[test]
    fn member_diagnostic_identifies_both_declarations_across_sources() {
        let paths = ["base.idl".into(), "partial.idl".into()];
        let sources = [
            "interface X { attribute long value; };".to_owned(),
            "partial interface X { attribute long _value; };".to_owned(),
        ];
        let index = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let error = members::build(&index).unwrap_err();
        let text = positioned_error(
            &paths,
            &sources,
            &error.kind,
            error.location.as_ref(),
            error.previous.as_ref(),
        );
        assert_eq!(
            text,
            "partial.idl:1:38: DuplicateMember (erste Deklaration: base.idl:1:30)"
        );
    }
    #[test]
    fn type_diagnostic_reports_the_alias_use_in_the_correct_source() {
        let paths = ["types.idl".into(), "api.idl".into()];
        let sources = [
            "typedef sequence<long> Values;".to_owned(),
            "interface X { attribute Values value; };".to_owned(),
        ];
        let index = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let members = members::build(&index).unwrap();
        let error = types::build(&index, &members).unwrap_err();
        assert_eq!(
            positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
            "api.idl:1:25: AttributeType"
        );
    }
    #[test]
    fn dictionary_cycle_diagnostic_identifies_a_field_across_sources() {
        let paths = ["left.idl".into(), "right.idl".into()];
        let sources = [
            "dictionary A { B next; };".to_owned(),
            "dictionary B { A back; };".to_owned(),
        ];
        let index = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let members = members::build(&index).unwrap();
        let error = types::build(&index, &members).unwrap_err();
        assert_eq!(
            positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
            "right.idl:1:18: DictionaryCycle"
        );
    }
    #[test]
    fn ambiguous_union_diagnostic_points_to_the_union_in_its_own_file() {
        let paths = ["types.idl".into(), "api.idl".into()];
        let sources = [
            "enum Name {\"x\"};".to_owned(),
            "typedef (Name or DOMString) Choice;".to_owned(),
        ];
        let index = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        let members = members::build(&index).unwrap();
        let error = types::build(&index, &members).unwrap_err();
        assert_eq!(
            positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
            "api.idl:1:9: IndistinguishableUnion"
        );
    }
    #[test]
    fn literal_diagnostics_keep_cross_file_locations_and_unicode_columns() {
        let paths = ["types.idl".into(), "api.idl".into()];
        for (declaration, expected) in [
            (
                "interface I { const Count n = 18446744073709551616; };",
                "api.idl:2:31: ConstantValue",
            ),
            (
                "dictionary D { State value = \"off\"; };",
                "api.idl:2:30: DefaultValue",
            ),
        ] {
            let sources = [
                "typedef unsigned long long Count; enum State {\"on\"};".to_owned(),
                format!("/*😀*/\n{declaration}"),
            ];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let error = types::build(&index, &members).unwrap_err();
            assert_eq!(
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn special_member_diagnostics_keep_actual_cross_file_type_locations() {
        let paths = ["api.idl".into(), "types.idl".into()];
        for (source, expected) in [
            (
                "interface I { getter long get(Key key); };",
                "api.idl:1:31: SpecialOperationKey",
            ),
            (
                "interface I { stringifier attribute Key text; };",
                "api.idl:1:37: StringifierType",
            ),
        ] {
            let sources = [source.to_owned(), "typedef ByteString Key;".to_owned()];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let error = types::build(&index, &members).unwrap_err();
            assert_eq!(
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn collection_diagnostics_report_the_conflicting_member_or_type_in_its_source() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, base, expected) in [
            (
                "interface I : Base { maplike<DOMString,long>; };",
                "interface Base { readonly attribute long keys; };",
                "base.idl:1:42: CollectionMemberName",
            ),
            (
                "interface I { readonly attribute unsigned long length; getter long item(unsigned long index); iterable<double>; };",
                "interface Base {};",
                "api.idl:1:104: ValueIteratorType",
            ),
            (
                "interface I { async_iterable<long>(long count); };",
                "interface Base {};",
                "api.idl:1:41: AsyncIteratorArgument",
            ),
        ] {
            let sources = [api.to_owned(), base.to_owned()];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let error = types::build(&index, &members).unwrap_err();
            assert_eq!(
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn json_diagnostics_point_to_return_use_and_argument_in_their_source() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, base, expected) in [
            (
                "interface I { Data toJSON(); };",
                "dictionary Data { any value; };",
                "api.idl:1:15: ToJSONType",
            ),
            (
                "interface I {};",
                "partial interface I { object toJSON(optional long value); };",
                "base.idl:1:51: ToJSONArguments",
            ),
        ] {
            let sources = [api.to_owned(), base.to_owned()];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let error = types::build(&index, &members).unwrap_err();
            assert_eq!(
                positioned_error(&paths, &sources, &error.kind, error.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn array_diagnostics_report_cross_file_use_and_element_positions() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, base, expected) in [
            (
                "interface I { Values run(); };",
                "typedef FrozenArray<long> Values;",
                "api.idl:1:15: FrozenArrayUse",
            ),
            (
                "interface I { static attribute Values values; };",
                "typedef ObservableArray<long> Values;",
                "api.idl:1:32: ObservableArrayUse",
            ),
            (
                "interface I { attribute ObservableArray<Item> values; };",
                "typedef sequence<long> Item;",
                "api.idl:1:41: ObservableArrayElement",
            ),
        ] {
            let sources = [api.to_owned(), base.to_owned()];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let e = types::build(&index, &members).unwrap_err();
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn type_attribute_diagnostics_report_forms_and_cross_file_use_sites() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, base, token, kind) in [
            (
                "interface I { undefined run([Clamp] Value value); };",
                "typedef DOMString Value;",
                "Value",
                types::ErrorKind::TypeAttributeTarget,
            ),
            (
                "interface I { readonly attribute Value value; };",
                "typedef [Clamp] long Value;",
                "Value",
                types::ErrorKind::TypeAttributeReadonly,
            ),
            (
                "interface I { undefined run([Clamp=No] long value); };",
                "interface Base {};",
                "Clamp",
                types::ErrorKind::TypeAttributeForm,
            ),
        ] {
            let sources = [api.to_owned(), base.to_owned()];
            let index =
                index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let members = members::build(&index).unwrap();
            let e = types::build(&index, &members).unwrap_err();
            assert_eq!(e.kind, kind);
            let expected = format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn member_attribute_diagnostics_report_alias_use_member_name_and_form() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, base, token, kind) in [
            (
                "interface I { [SameObject] readonly attribute Value value; };",
                "typedef object? Value;",
                "Value",
                types::ErrorKind::MemberAttributeType,
            ),
            (
                "interface I { [Replaceable] attribute object value; };",
                "interface Value {};",
                "value",
                types::ErrorKind::MemberAttributeReadonly,
            ),
            (
                "interface I { [NewObject=No] Value run(); };",
                "interface Value {};",
                "NewObject",
                types::ErrorKind::MemberAttributeForm,
            ),
        ] {
            let sources = [api.to_owned(), base.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let e = types::build(&i, &m).unwrap_err();
            assert_eq!(e.kind, kind);
            let expected = format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn forwarding_diagnostics_report_annotation_and_member_positions() {
        let paths = ["api.idl".into(), "base.idl".into()];
        for (api, token, kind) in [
            (
                "interface I { [PutForwards=missing] readonly attribute Value value; };",
                "PutForwards",
                types::ErrorKind::ForwardTarget,
            ),
            (
                "interface I { [PutForwards()] readonly attribute Value value; };",
                "PutForwards",
                types::ErrorKind::ForwardForm,
            ),
            (
                "interface I { [PutForwards=text] attribute Value value; };",
                "value",
                types::ErrorKind::ForwardReadonly,
            ),
        ] {
            let sources = [
                api.to_owned(),
                "interface Value { attribute long text; };".to_owned(),
            ];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let e = types::build(&i, &m).unwrap_err();
            assert_eq!(e.kind, kind);
            let expected = format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn context_diagnostics_keep_cross_file_fragments_and_overload_positions() {
        let paths = ["base.idl".into(), "api.idl".into()];
        for (base, api, token, kind) in [
            (
                "[SecureContext] interface Parent {};",
                "interface Child : Parent {};",
                "Child",
                types::ErrorKind::ContextAttributeInheritance,
            ),
            (
                "[CrossOriginIsolated] interface I {};",
                "partial interface I { [SecureContext] undefined run(); };",
                "SecureContext",
                types::ErrorKind::ContextAttributeConflict,
            ),
            (
                "interface I {};",
                "partial interface I { [SecureContext] undefined run(long value); undefined run(DOMString value); };",
                "run(DOMString",
                types::ErrorKind::ContextAttributeOverload,
            ),
        ] {
            let sources = [base.to_owned(), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let e = types::build(&i, &m).unwrap_err();
            assert_eq!(e.kind, kind);
            let expected = format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
    #[test]
    fn global_diagnostics_keep_partial_member_and_ancestor_locations() {
        let paths = ["base.idl".into(), "api.idl".into()];
        for (base, api, token, kind) in [
            (
                "interface I {};",
                "[Global=Window] partial interface I {};",
                "Global",
                types::ErrorKind::GlobalPartialGetter,
            ),
            (
                "[Global=Window] interface I { undefined run(); };",
                "partial interface I { static undefined run(); };",
                "run",
                types::ErrorKind::GlobalDuplicateMember,
            ),
            (
                "[LegacyOverrideBuiltIns] interface Parent {};",
                "[Global=Window] interface Child : Parent {};",
                "Global",
                types::ErrorKind::GlobalLegacyOverride,
            ),
        ] {
            let sources = [base.to_owned(), api.to_owned()];
            let i = index::build(&sources.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
            let m = members::build(&i).unwrap();
            let e = types::build(&i, &m).unwrap_err();
            assert_eq!(e.kind, kind);
            let expected = format!("api.idl:1:{}: {kind:?}", api.find(token).unwrap() + 1);
            assert_eq!(
                positioned_error(&paths, &sources, &e.kind, e.location.as_ref(), None),
                expected
            );
        }
    }
}
