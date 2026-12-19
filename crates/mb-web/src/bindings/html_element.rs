//! Die Schnittstellen der HTML-Elemente (HTML, Abschnitte 3.2.8, 4 und 16)
//! mit ihren spiegelnden Attributen ([`super::reflect`]), Schritt 19a.
//!
//! Jedes Element aus HTML bekommt die Schnittstelle, die der Index der
//! Elemente nennt ([`html_interface`]): ein gültiger Name eines Custom
//! Elements `HTMLElement`, jeder andere unbekannte Name
//! `HTMLUnknownElement`. Die Konstruktoren am Fenster sind
//! [HTMLConstructor] ([`super::custom_elements::html_constructor`]),
//! außer an `HTMLMediaElement` und `HTMLUnknownElement`, die keinen haben.
//!
//! Die spiegelnden Attribute stehen in Tabellen je Schnittstelle, in der
//! Reihenfolge der IDL aus der Spezifikation. Attribute mit eigenem
//! Verhalten haben eigene Funktionen: `hidden`, `translate` und `tabIndex`
//! an `HTMLElement`, `text` an `title`, `a` und `script`, `async` und
//! `HTMLScriptElement.supports()`, `href` an `base` und die Teile der URL
//! an `a` und `area` (HTMLHyperlinkElementUtils). Was ein Element außer
//! seinen Attributen tut, kommt später: `HTMLInputElement` hat noch kein
//! `value`, `HTMLImageElement` lädt nichts.
//!
//! Die Attribute aus `DOMTokenList` (`relList`, `sizes`, `sandbox`,
//! `blocking`, `htmlFor` an `output`) kommen aus [`super::token_list`].
//!
//! `dataset` kommt aus [`super::dataset`].
//!
//! Noch nicht da sind die Attribute mit eigenem Verhalten an Formularen (`value`, `checked`, `labels`,
//! `autocomplete`; 19d), an Medien, Bildern, `meter`, `progress`, `dialog`
//! und `marquee`, die Layout oder Laden brauchen, `nonce` mit seinem
//! internen Feld, dazu `draggable`, `spellcheck`, `autocapitalize`,
//! `autocorrect` und `writingSuggestions`.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_base::DomString;
use mb_dom::{NodeId, NodeKind};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::{Builtin, BuiltinCall};
use mb_js::heap::{Local, Scope};
use mb_js::platform::{Attribute, Interface, idl, illegal_constructor};
use mb_js::value::Kind as ValueKind;
use mb_url::Url;

use super::activation;
use super::attributes::{attribute_value, remove_attribute_value, set_attribute_value};
use super::dataset;
use super::document::{DOCUMENT, charge_top_level};
use super::element::{
    ELEMENT, HTML_BODY_ELEMENT, HTML_ELEMENT, HTML_FRAME_SET_ELEMENT, HTML_TEMPLATE_ELEMENT,
};
use super::event_handlers::{BODY_WINDOW, FRAME_SET_WINDOW, HTML_ELEMENT_GLOBAL};
use super::forms;
use super::node::{charge_mutation, finish_mutation, this_node};
use super::reflect::{Keywords, Kind, parse_integer, reflect, resolve};
use super::token_list;
use super::validation;
use super::{
    boolean, dom_string_value, entry, interface_object, measure, number, require_arguments,
    str_value, to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::WindowHost;

use Kind::{Boolean, Clamped, Enumerated, FormAction, Long, NonNegative, NullToEmpty};
use Kind::{Positive, PositiveWithFallback, Str, Unsigned, Url as UrlKind};

// Schlüsselwörter aufgezählter Attribute

/// *CORS settings attribute*: `crossOrigin`.
static CORS: Keywords = Keywords {
    keywords: &[
        ("anonymous", "anonymous"),
        ("use-credentials", "use-credentials"),
    ],
    missing: None,
    invalid: Some("anonymous"),
    empty: Some("anonymous"),
    nullable: true,
};

/// *referrer policy attribute*: `referrerPolicy`.
static REFERRER_POLICY: Keywords = Keywords {
    keywords: &[
        ("", ""),
        ("no-referrer", "no-referrer"),
        ("no-referrer-when-downgrade", "no-referrer-when-downgrade"),
        ("same-origin", "same-origin"),
        ("origin", "origin"),
        ("strict-origin", "strict-origin"),
        ("origin-when-cross-origin", "origin-when-cross-origin"),
        (
            "strict-origin-when-cross-origin",
            "strict-origin-when-cross-origin",
        ),
        ("unsafe-url", "unsafe-url"),
    ],
    missing: Some(""),
    invalid: Some(""),
    empty: None,
    nullable: false,
};

/// `fetchpriority`
static FETCH_PRIORITY: Keywords = Keywords {
    keywords: &[("high", "high"), ("low", "low"), ("auto", "auto")],
    missing: Some("auto"),
    invalid: Some("auto"),
    empty: None,
    nullable: false,
};

/// `dir`
static DIR: Keywords = Keywords::plain(&[("ltr", "ltr"), ("rtl", "rtl"), ("auto", "auto")]);

/// `inputmode`
static INPUT_MODE: Keywords = Keywords::plain(&[
    ("none", "none"),
    ("text", "text"),
    ("tel", "tel"),
    ("url", "url"),
    ("email", "email"),
    ("numeric", "numeric"),
    ("decimal", "decimal"),
    ("search", "search"),
]);

/// `enterkeyhint`
static ENTER_KEY_HINT: Keywords = Keywords::plain(&[
    ("enter", "enter"),
    ("done", "done"),
    ("go", "go"),
    ("next", "next"),
    ("previous", "previous"),
    ("search", "search"),
    ("send", "send"),
]);

/// `popover`
static POPOVER: Keywords = Keywords {
    keywords: &[("auto", "auto"), ("manual", "manual"), ("hint", "hint")],
    missing: None,
    invalid: Some("manual"),
    empty: Some("auto"),
    nullable: true,
};

/// `popovertargetaction`
static POPOVER_TARGET_ACTION: Keywords = Keywords {
    keywords: &[("toggle", "toggle"), ("show", "show"), ("hide", "hide")],
    missing: Some("toggle"),
    invalid: Some("toggle"),
    empty: None,
    nullable: false,
};

/// `decoding` an `img`
static DECODING: Keywords = Keywords {
    keywords: &[("sync", "sync"), ("async", "async"), ("auto", "auto")],
    missing: Some("auto"),
    invalid: Some("auto"),
    empty: None,
    nullable: false,
};

/// `loading` an `img` und `iframe`
static LOADING: Keywords = Keywords {
    keywords: &[("lazy", "lazy"), ("eager", "eager")],
    missing: Some("eager"),
    invalid: Some("eager"),
    empty: None,
    nullable: false,
};

/// `kind` an `track`
static TRACK_KIND: Keywords = Keywords {
    keywords: &[
        ("subtitles", "subtitles"),
        ("captions", "captions"),
        ("descriptions", "descriptions"),
        ("chapters", "chapters"),
        ("metadata", "metadata"),
    ],
    missing: Some("subtitles"),
    invalid: Some("metadata"),
    empty: None,
    nullable: false,
};

/// `as` an `link`: die *potential destinations* aus Fetch.
static LINK_AS: Keywords = Keywords::plain(&[
    ("fetch", "fetch"),
    ("audio", "audio"),
    ("audioworklet", "audioworklet"),
    ("document", "document"),
    ("embed", "embed"),
    ("font", "font"),
    ("frame", "frame"),
    ("iframe", "iframe"),
    ("image", "image"),
    ("json", "json"),
    ("manifest", "manifest"),
    ("object", "object"),
    ("paintworklet", "paintworklet"),
    ("report", "report"),
    ("script", "script"),
    ("serviceworker", "serviceworker"),
    ("sharedworker", "sharedworker"),
    ("style", "style"),
    ("track", "track"),
    ("video", "video"),
    ("webidentity", "webidentity"),
    ("worker", "worker"),
    ("xslt", "xslt"),
]);

/// `preload` an Medien: Ohne Attribut und mit ungültigem Wert gilt
/// *metadata*, wie es HTML vorschlägt; leer ist es *auto*.
static PRELOAD: Keywords = Keywords {
    keywords: &[
        ("none", "none"),
        ("metadata", "metadata"),
        ("auto", "auto"),
        ("", "auto"),
    ],
    missing: Some("metadata"),
    invalid: Some("metadata"),
    empty: None,
    nullable: false,
};

/// `autocomplete` an `form`
static FORM_AUTOCOMPLETE: Keywords = Keywords {
    keywords: &[("on", "on"), ("off", "off")],
    missing: Some("on"),
    invalid: Some("on"),
    empty: None,
    nullable: false,
};

const ENCTYPES: &[(&str, &str)] = &[
    (
        "application/x-www-form-urlencoded",
        "application/x-www-form-urlencoded",
    ),
    ("multipart/form-data", "multipart/form-data"),
    ("text/plain", "text/plain"),
];

/// `enctype` an `form`
static ENCTYPE: Keywords = Keywords {
    keywords: ENCTYPES,
    missing: Some("application/x-www-form-urlencoded"),
    invalid: Some("application/x-www-form-urlencoded"),
    empty: None,
    nullable: false,
};

/// `formenctype` an `button` und `input`: ohne Vorgabe für ein fehlendes
/// Attribut.
static FORM_ENCTYPE: Keywords = Keywords {
    keywords: ENCTYPES,
    missing: None,
    invalid: Some("application/x-www-form-urlencoded"),
    empty: None,
    nullable: false,
};

const METHODS: &[(&str, &str)] = &[("get", "get"), ("post", "post"), ("dialog", "dialog")];

/// `method` an `form`
static METHOD: Keywords = Keywords {
    keywords: METHODS,
    missing: Some("get"),
    invalid: Some("get"),
    empty: None,
    nullable: false,
};

/// `formmethod` an `button` und `input`
static FORM_METHOD: Keywords = Keywords {
    keywords: METHODS,
    missing: None,
    invalid: Some("get"),
    empty: None,
    nullable: false,
};

/// `type` an `input`
static INPUT_TYPE: Keywords = Keywords {
    keywords: &[
        ("hidden", "hidden"),
        ("text", "text"),
        ("search", "search"),
        ("tel", "tel"),
        ("url", "url"),
        ("email", "email"),
        ("password", "password"),
        ("date", "date"),
        ("month", "month"),
        ("week", "week"),
        ("time", "time"),
        ("datetime-local", "datetime-local"),
        ("number", "number"),
        ("range", "range"),
        ("color", "color"),
        ("checkbox", "checkbox"),
        ("radio", "radio"),
        ("file", "file"),
        ("submit", "submit"),
        ("image", "image"),
        ("reset", "reset"),
        ("button", "button"),
    ],
    missing: Some("text"),
    invalid: Some("text"),
    empty: None,
    nullable: false,
};

/// `scope` an `th` und `td`
static CELL_SCOPE: Keywords = Keywords::plain(&[
    ("row", "row"),
    ("col", "col"),
    ("rowgroup", "rowgroup"),
    ("colgroup", "colgroup"),
]);

/// `shadowrootmode` an `template`
static SHADOW_ROOT_MODE: Keywords = Keywords::plain(&[("open", "open"), ("closed", "closed")]);

/// `shadowrootslotassignment` an `template`
static SHADOW_ROOT_SLOT_ASSIGNMENT: Keywords = Keywords {
    keywords: &[("named", "named"), ("manual", "manual")],
    missing: Some("named"),
    invalid: Some("named"),
    empty: None,
    nullable: false,
};

// Schnittstellen ohne eigenes Verhalten

/// Eine Schnittstelle `$interface` mit dem Namen `$name` und
/// [HTMLConstructor]: ohne eigene Attribute, mit einer Tabelle spiegelnder
/// Attribute im Modul `$module` oder mit Listen von Attributen (`mixins`).
macro_rules! element {
    ($interface:ident = $name:literal : $parent:ident, mixins [$($mixin:expr),* $(,)?]
        $(, operations $operations:expr)?) => {
        pub(crate) static $interface: Interface = Interface {
            parent: Some(&$parent),
            mixin_attributes: &[$($mixin),*],
            $(operations: $operations,)?
            ..Interface::new($name, {
                static OBJECT: Builtin =
                    interface_object($name, 0, html_constructor!($interface));
                &OBJECT
            })
        };
    };
    ($interface:ident = $name:literal : $parent:ident, $module:ident {
        $($idl:literal = $attribute:literal : $kind:expr),+ $(,)?
    }) => {
        reflect!($module for $interface { $($idl = $attribute : $kind),+ });
        element!($interface = $name : $parent, mixins [&$module::ATTRIBUTES]);
    };
    ($interface:ident = $name:literal : $parent:ident) => {
        element!($interface = $name : $parent, mixins []);
    };
}

// Die spiegelnden Attribute von HTMLElement (3.2.8, 6.6.3 und 6.7.4) und
// von HTMLOrSVGElement (`autofocus`); `hidden`, `translate` und
// `tabIndex` haben eigenes Verhalten.
reflect!(html for HTML_ELEMENT {
    "title" = "title": Str,
    "lang" = "lang": Str,
    "dir" = "dir": Enumerated(&DIR),
    "accessKey" = "accesskey": Str,
    "inert" = "inert": Boolean,
    "popover" = "popover": Enumerated(&POPOVER),
    "enterKeyHint" = "enterkeyhint": Enumerated(&ENTER_KEY_HINT),
    "inputMode" = "inputmode": Enumerated(&INPUT_MODE),
    "autofocus" = "autofocus": Boolean,
});

static HIDDEN_GETTER: Builtin = entry("get hidden", 0, get_hidden);
static HIDDEN_SETTER: Builtin = entry("set hidden", 1, ce_reactions!(set_hidden));
static TRANSLATE_GETTER: Builtin = entry("get translate", 0, get_translate);
static TRANSLATE_SETTER: Builtin = entry("set translate", 1, ce_reactions!(set_translate));
static TAB_INDEX_GETTER: Builtin = entry("get tabIndex", 0, get_tab_index);
static TAB_INDEX_SETTER: Builtin = entry("set tabIndex", 1, ce_reactions!(set_tab_index));

static HTML_ELEMENT_OWN: [Attribute; 4] = [
    Attribute::writable("hidden", &HIDDEN_GETTER, &HIDDEN_SETTER),
    Attribute::writable("translate", &TRANSLATE_GETTER, &TRANSLATE_SETTER),
    Attribute::readonly("dataset", &dataset::DATASET_GETTER),
    Attribute::writable("tabIndex", &TAB_INDEX_GETTER, &TAB_INDEX_SETTER),
];

/// Die Attribute von `HTMLElement`: die spiegelnden, die mit eigenem
/// Verhalten, dann die Ereignishandler aus GlobalEventHandlers.
pub(crate) static HTML_ELEMENT_MIXINS: [&[Attribute]; 3] =
    [&html::ATTRIBUTES, &HTML_ELEMENT_OWN, &HTML_ELEMENT_GLOBAL];

// `slot` an `Element` (DOM Standard, Abschnitt 4.9).
reflect!(element for ELEMENT {
    "slot" = "slot": Str,
});

/// Die spiegelnden Attribute von `Element` und `assignedSlot` aus dem
/// Mixin Slottable.
pub(crate) static ELEMENT_MIXINS: [&[Attribute]; 2] =
    [&element::ATTRIBUTES, &super::slots::ELEMENT_SLOTTABLE];

element!(HTML_HTML_ELEMENT = "HTMLHtmlElement": HTML_ELEMENT, html_html { "version" = "version": Str });
element!(HTML_HEAD_ELEMENT = "HTMLHeadElement": HTML_ELEMENT);
element!(HTML_BASE_ELEMENT = "HTMLBaseElement": HTML_ELEMENT, mixins [&BASE_OWN, &html_base::ATTRIBUTES]);
reflect!(html_base for HTML_BASE_ELEMENT { "target" = "target": Str });
element!(HTML_LINK_ELEMENT = "HTMLLinkElement": HTML_ELEMENT, mixins [
    &html_link::ATTRIBUTES,
    &token_list::LINK_TOKEN_LISTS,
]);
reflect!(html_link for HTML_LINK_ELEMENT {
    "href" = "href": UrlKind,
    "crossOrigin" = "crossorigin": Enumerated(&CORS),
    "rel" = "rel": Str,
    "as" = "as": Enumerated(&LINK_AS),
    "media" = "media": Str,
    "integrity" = "integrity": Str,
    "hreflang" = "hreflang": Str,
    "type" = "type": Str,
    "imageSrcset" = "imagesrcset": Str,
    "imageSizes" = "imagesizes": Str,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "disabled" = "disabled": Boolean,
    "fetchPriority" = "fetchpriority": Enumerated(&FETCH_PRIORITY),
    "charset" = "charset": Str,
    "rev" = "rev": Str,
    "target" = "target": Str,
});
element!(HTML_META_ELEMENT = "HTMLMetaElement": HTML_ELEMENT, html_meta {
    "name" = "name": Str,
    "httpEquiv" = "http-equiv": Str,
    "content" = "content": Str,
    "media" = "media": Str,
    "scheme" = "scheme": Str,
});
element!(HTML_STYLE_ELEMENT = "HTMLStyleElement": HTML_ELEMENT, mixins [
    &html_style::ATTRIBUTES,
    &token_list::STYLE_TOKEN_LISTS,
]);
reflect!(html_style for HTML_STYLE_ELEMENT {
    "media" = "media": Str,
    "type" = "type": Str,
});
reflect!(html_body for HTML_BODY_ELEMENT {
    "text" = "text": NullToEmpty,
    "link" = "link": NullToEmpty,
    "vLink" = "vlink": NullToEmpty,
    "aLink" = "alink": NullToEmpty,
    "bgColor" = "bgcolor": NullToEmpty,
    "background" = "background": Str,
});
/// Die Attribute von `HTMLBodyElement`: die spiegelnden, dann die Handler
/// aus WindowEventHandlers; sie gehören dem Fenster.
pub(crate) static BODY_MIXINS: [&[Attribute]; 2] = [&html_body::ATTRIBUTES, &BODY_WINDOW];
element!(HTML_HEADING_ELEMENT = "HTMLHeadingElement": HTML_ELEMENT, html_heading { "align" = "align": Str });
element!(HTML_PARAGRAPH_ELEMENT = "HTMLParagraphElement": HTML_ELEMENT, html_paragraph { "align" = "align": Str });
element!(HTML_HR_ELEMENT = "HTMLHRElement": HTML_ELEMENT, html_hr {
    "align" = "align": Str,
    "color" = "color": Str,
    "noShade" = "noshade": Boolean,
    "size" = "size": Str,
    "width" = "width": Str,
});
element!(HTML_PRE_ELEMENT = "HTMLPreElement": HTML_ELEMENT, html_pre { "width" = "width": Long(0) });
element!(HTML_QUOTE_ELEMENT = "HTMLQuoteElement": HTML_ELEMENT, html_quote { "cite" = "cite": UrlKind });
element!(HTML_O_LIST_ELEMENT = "HTMLOListElement": HTML_ELEMENT, html_ol {
    "reversed" = "reversed": Boolean,
    "start" = "start": Long(1),
    "type" = "type": Str,
    "compact" = "compact": Boolean,
});
element!(HTML_U_LIST_ELEMENT = "HTMLUListElement": HTML_ELEMENT, html_ul {
    "compact" = "compact": Boolean,
    "type" = "type": Str,
});
element!(HTML_MENU_ELEMENT = "HTMLMenuElement": HTML_ELEMENT, html_menu { "compact" = "compact": Boolean });
element!(HTML_LI_ELEMENT = "HTMLLIElement": HTML_ELEMENT, html_li {
    "value" = "value": Long(0),
    "type" = "type": Str,
});
element!(HTML_D_LIST_ELEMENT = "HTMLDListElement": HTML_ELEMENT, html_dl { "compact" = "compact": Boolean });
element!(HTML_DIV_ELEMENT = "HTMLDivElement": HTML_ELEMENT, html_div { "align" = "align": Str });
static ANCHOR_OBJECT: Builtin = interface_object(
    "HTMLAnchorElement",
    0,
    html_constructor!(HTML_ANCHOR_ELEMENT),
);

/// `HTMLAnchorElement` mit HTMLHyperlinkElementUtils, dessen `href` der
/// *stringifier* ist (`toString()`).
pub(crate) static HTML_ANCHOR_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_anchor::ATTRIBUTES,
        &ANCHOR_OWN,
        &token_list::ANCHOR_TOKEN_LISTS,
        &anchor_url::ATTRIBUTES,
    ],
    operations: &anchor_url::OPERATIONS,
    ..Interface::new("HTMLAnchorElement", &ANCHOR_OBJECT)
};
reflect!(html_anchor for HTML_ANCHOR_ELEMENT {
    "target" = "target": Str,
    "download" = "download": Str,
    "ping" = "ping": Str,
    "rel" = "rel": Str,
    "hreflang" = "hreflang": Str,
    "type" = "type": Str,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "coords" = "coords": Str,
    "charset" = "charset": Str,
    "name" = "name": Str,
    "rev" = "rev": Str,
    "shape" = "shape": Str,
});
element!(HTML_DATA_ELEMENT = "HTMLDataElement": HTML_ELEMENT, html_data { "value" = "value": Str });
element!(HTML_TIME_ELEMENT = "HTMLTimeElement": HTML_ELEMENT, html_time { "dateTime" = "datetime": Str });
element!(HTML_SPAN_ELEMENT = "HTMLSpanElement": HTML_ELEMENT);
element!(HTML_BR_ELEMENT = "HTMLBRElement": HTML_ELEMENT, html_br { "clear" = "clear": Str });
element!(HTML_MOD_ELEMENT = "HTMLModElement": HTML_ELEMENT, html_mod {
    "cite" = "cite": UrlKind,
    "dateTime" = "datetime": Str,
});
element!(HTML_PICTURE_ELEMENT = "HTMLPictureElement": HTML_ELEMENT);
element!(HTML_SOURCE_ELEMENT = "HTMLSourceElement": HTML_ELEMENT, html_source {
    "src" = "src": UrlKind,
    "type" = "type": Str,
    "srcset" = "srcset": Str,
    "sizes" = "sizes": Str,
    "media" = "media": Str,
    "width" = "width": Unsigned(0),
    "height" = "height": Unsigned(0),
});
element!(HTML_IMAGE_ELEMENT = "HTMLImageElement": HTML_ELEMENT, html_image {
    "alt" = "alt": Str,
    "src" = "src": UrlKind,
    "srcset" = "srcset": Str,
    "sizes" = "sizes": Str,
    "crossOrigin" = "crossorigin": Enumerated(&CORS),
    "useMap" = "usemap": Str,
    "isMap" = "ismap": Boolean,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "decoding" = "decoding": Enumerated(&DECODING),
    "loading" = "loading": Enumerated(&LOADING),
    "fetchPriority" = "fetchpriority": Enumerated(&FETCH_PRIORITY),
    "name" = "name": Str,
    "lowsrc" = "lowsrc": UrlKind,
    "align" = "align": Str,
    "hspace" = "hspace": Unsigned(0),
    "vspace" = "vspace": Unsigned(0),
    "longDesc" = "longdesc": UrlKind,
    "border" = "border": NullToEmpty,
});
static I_FRAME_OBJECT: Builtin = interface_object(
    "HTMLIFrameElement",
    0,
    html_constructor!(HTML_I_FRAME_ELEMENT),
);

/// `HTMLIFrameElement` mit dem Zugang zu seinem Frame
/// ([`super::iframe`]).
pub(crate) static HTML_I_FRAME_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_iframe::ATTRIBUTES,
        &token_list::IFRAME_TOKEN_LISTS,
        &super::iframe::ATTRIBUTES,
    ],
    operations: &super::iframe::OPERATIONS,
    ..Interface::new("HTMLIFrameElement", &I_FRAME_OBJECT)
};
reflect!(html_iframe for HTML_I_FRAME_ELEMENT {
    "src" = "src": UrlKind,
    "srcdoc" = "srcdoc": Str,
    "name" = "name": Str,
    "allow" = "allow": Str,
    "allowFullscreen" = "allowfullscreen": Boolean,
    "width" = "width": Str,
    "height" = "height": Str,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "loading" = "loading": Enumerated(&LOADING),
    "align" = "align": Str,
    "scrolling" = "scrolling": Str,
    "frameBorder" = "frameborder": Str,
    "longDesc" = "longdesc": UrlKind,
    "marginHeight" = "marginheight": NullToEmpty,
    "marginWidth" = "marginwidth": NullToEmpty,
});
element!(HTML_EMBED_ELEMENT = "HTMLEmbedElement": HTML_ELEMENT, html_embed {
    "src" = "src": UrlKind,
    "type" = "type": Str,
    "width" = "width": Str,
    "height" = "height": Str,
    "align" = "align": Str,
    "name" = "name": Str,
});
element!(HTML_OBJECT_ELEMENT = "HTMLObjectElement": HTML_ELEMENT, mixins [
    &html_object::ATTRIBUTES,
    &forms::OBJECT_OWN,
    &validation::OBJECT_ATTRIBUTES,
], operations &forms::OBJECT_OPERATIONS);
reflect!(html_object for HTML_OBJECT_ELEMENT {
    "data" = "data": UrlKind,
    "type" = "type": Str,
    "name" = "name": Str,
    "width" = "width": Str,
    "height" = "height": Str,
    "align" = "align": Str,
    "archive" = "archive": Str,
    "code" = "code": Str,
    "declare" = "declare": Boolean,
    "hspace" = "hspace": Unsigned(0),
    "standby" = "standby": Str,
    "vspace" = "vspace": Unsigned(0),
    "codeBase" = "codebase": UrlKind,
    "codeType" = "codetype": Str,
    "useMap" = "usemap": Str,
    "border" = "border": NullToEmpty,
});
reflect!(html_media for HTML_MEDIA_ELEMENT {
    "src" = "src": UrlKind,
    "crossOrigin" = "crossorigin": Enumerated(&CORS),
    "preload" = "preload": Enumerated(&PRELOAD),
    "autoplay" = "autoplay": Boolean,
    "loop" = "loop": Boolean,
    "controls" = "controls": Boolean,
    "defaultMuted" = "muted": Boolean,
});
static MEDIA_OBJECT: Builtin = interface_object("HTMLMediaElement", 0, illegal_constructor);

/// `HTMLMediaElement` hat keinen Konstruktor, nur `audio` und `video`.
pub(crate) static HTML_MEDIA_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[&html_media::ATTRIBUTES],
    ..Interface::new("HTMLMediaElement", &MEDIA_OBJECT)
};
element!(HTML_VIDEO_ELEMENT = "HTMLVideoElement": HTML_MEDIA_ELEMENT, html_video {
    "width" = "width": Unsigned(0),
    "height" = "height": Unsigned(0),
    "poster" = "poster": UrlKind,
    "playsInline" = "playsinline": Boolean,
});
element!(HTML_AUDIO_ELEMENT = "HTMLAudioElement": HTML_MEDIA_ELEMENT);
element!(HTML_TRACK_ELEMENT = "HTMLTrackElement": HTML_ELEMENT, html_track {
    "kind" = "kind": Enumerated(&TRACK_KIND),
    "src" = "src": UrlKind,
    "srclang" = "srclang": Str,
    "label" = "label": Str,
    "default" = "default": Boolean,
});
element!(HTML_MAP_ELEMENT = "HTMLMapElement": HTML_ELEMENT, html_map { "name" = "name": Str });
static AREA_OBJECT: Builtin =
    interface_object("HTMLAreaElement", 0, html_constructor!(HTML_AREA_ELEMENT));

/// `HTMLAreaElement` mit HTMLHyperlinkElementUtils.
pub(crate) static HTML_AREA_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_area::ATTRIBUTES,
        &token_list::AREA_TOKEN_LISTS,
        &area_url::ATTRIBUTES,
    ],
    operations: &area_url::OPERATIONS,
    ..Interface::new("HTMLAreaElement", &AREA_OBJECT)
};
reflect!(html_area for HTML_AREA_ELEMENT {
    "alt" = "alt": Str,
    "coords" = "coords": Str,
    "shape" = "shape": Str,
    "target" = "target": Str,
    "download" = "download": Str,
    "ping" = "ping": Str,
    "rel" = "rel": Str,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "noHref" = "nohref": Boolean,
});
element!(HTML_TABLE_ELEMENT = "HTMLTableElement": HTML_ELEMENT, html_table {
    "align" = "align": Str,
    "border" = "border": Str,
    "frame" = "frame": Str,
    "rules" = "rules": Str,
    "summary" = "summary": Str,
    "width" = "width": Str,
    "bgColor" = "bgcolor": NullToEmpty,
    "cellPadding" = "cellpadding": NullToEmpty,
    "cellSpacing" = "cellspacing": NullToEmpty,
});
element!(HTML_TABLE_CAPTION_ELEMENT = "HTMLTableCaptionElement": HTML_ELEMENT, html_caption { "align" = "align": Str });
element!(HTML_TABLE_COL_ELEMENT = "HTMLTableColElement": HTML_ELEMENT, html_col {
    "span" = "span": Clamped { min: 1, max: 1000, default: 1 },
    "align" = "align": Str,
    "ch" = "char": Str,
    "chOff" = "charoff": Str,
    "vAlign" = "valign": Str,
    "width" = "width": Str,
});
element!(HTML_TABLE_SECTION_ELEMENT = "HTMLTableSectionElement": HTML_ELEMENT, html_section {
    "align" = "align": Str,
    "ch" = "char": Str,
    "chOff" = "charoff": Str,
    "vAlign" = "valign": Str,
});
element!(HTML_TABLE_ROW_ELEMENT = "HTMLTableRowElement": HTML_ELEMENT, html_tr {
    "align" = "align": Str,
    "ch" = "char": Str,
    "chOff" = "charoff": Str,
    "vAlign" = "valign": Str,
    "bgColor" = "bgcolor": NullToEmpty,
});
element!(HTML_TABLE_CELL_ELEMENT = "HTMLTableCellElement": HTML_ELEMENT, html_cell {
    "colSpan" = "colspan": Clamped { min: 1, max: 1000, default: 1 },
    "rowSpan" = "rowspan": Clamped { min: 0, max: 65534, default: 1 },
    "headers" = "headers": Str,
    "scope" = "scope": Enumerated(&CELL_SCOPE),
    "abbr" = "abbr": Str,
    "align" = "align": Str,
    "axis" = "axis": Str,
    "height" = "height": Str,
    "width" = "width": Str,
    "ch" = "char": Str,
    "chOff" = "charoff": Str,
    "noWrap" = "nowrap": Boolean,
    "vAlign" = "valign": Str,
    "bgColor" = "bgcolor": NullToEmpty,
});
static FORM_OBJECT: Builtin =
    interface_object("HTMLFormElement", 0, html_constructor!(HTML_FORM_ELEMENT));

/// `HTMLFormElement` mit `elements`, Indizes und Namen ([`forms`]).
pub(crate) static HTML_FORM_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_form::ATTRIBUTES,
        &token_list::FORM_TOKEN_LISTS,
        &forms::FORM_OWN,
    ],
    operations: &forms::FORM_OPERATIONS,
    indexed: Some(&forms::FORM_INDEXED),
    named: Some(&forms::FORM_NAMED),
    ..Interface::new("HTMLFormElement", &FORM_OBJECT)
};
reflect!(html_form for HTML_FORM_ELEMENT {
    "acceptCharset" = "accept-charset": Str,
    "action" = "action": FormAction,
    "autocomplete" = "autocomplete": Enumerated(&FORM_AUTOCOMPLETE),
    "enctype" = "enctype": Enumerated(&ENCTYPE),
    "encoding" = "enctype": Enumerated(&ENCTYPE),
    "method" = "method": Enumerated(&METHOD),
    "name" = "name": Str,
    "noValidate" = "novalidate": Boolean,
    "target" = "target": Str,
    "rel" = "rel": Str,
});
element!(HTML_LABEL_ELEMENT = "HTMLLabelElement": HTML_ELEMENT, mixins [
    &html_label::ATTRIBUTES,
    &forms::LABEL_OWN,
]);
reflect!(html_label for HTML_LABEL_ELEMENT { "htmlFor" = "for": Str });
static CHECKED_GETTER: Builtin = entry("get checked", 0, activation::get_checked);
static CHECKED_SETTER: Builtin = entry("set checked", 1, activation::set_checked);
static INDETERMINATE_GETTER: Builtin = entry("get indeterminate", 0, activation::get_indeterminate);
static INDETERMINATE_SETTER: Builtin = entry("set indeterminate", 1, activation::set_indeterminate);
static INPUT_OWN: [Attribute; 2] = [
    Attribute::writable("checked", &CHECKED_GETTER, &CHECKED_SETTER),
    Attribute::writable(
        "indeterminate",
        &INDETERMINATE_GETTER,
        &INDETERMINATE_SETTER,
    ),
];
static INPUT_OBJECT: Builtin =
    interface_object("HTMLInputElement", 0, html_constructor!(HTML_INPUT_ELEMENT));

/// `HTMLInputElement` mit Wert und Auswahl ([`forms`]).
pub(crate) static HTML_INPUT_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_input::ATTRIBUTES,
        &INPUT_OWN,
        &forms::INPUT_OWN,
        &validation::INPUT_ATTRIBUTES,
    ],
    operations: &forms::INPUT_OPERATIONS,
    ..Interface::new("HTMLInputElement", &INPUT_OBJECT)
};
reflect!(html_input for HTML_INPUT_ELEMENT {
    "accept" = "accept": Str,
    "alt" = "alt": Str,
    "defaultChecked" = "checked": Boolean,
    "dirName" = "dirname": Str,
    "disabled" = "disabled": Boolean,
    "formAction" = "formaction": FormAction,
    "formEnctype" = "formenctype": Enumerated(&FORM_ENCTYPE),
    "formMethod" = "formmethod": Enumerated(&FORM_METHOD),
    "formNoValidate" = "formnovalidate": Boolean,
    "formTarget" = "formtarget": Str,
    "max" = "max": Str,
    "maxLength" = "maxlength": NonNegative(-1),
    "min" = "min": Str,
    "minLength" = "minlength": NonNegative(-1),
    "multiple" = "multiple": Boolean,
    "name" = "name": Str,
    "pattern" = "pattern": Str,
    "placeholder" = "placeholder": Str,
    "readOnly" = "readonly": Boolean,
    "required" = "required": Boolean,
    "size" = "size": Positive(20),
    "src" = "src": UrlKind,
    "step" = "step": Str,
    "type" = "type": Enumerated(&INPUT_TYPE),
    "defaultValue" = "value": Str,
    "align" = "align": Str,
    "useMap" = "usemap": Str,
    "popoverTargetAction" = "popovertargetaction": Enumerated(&POPOVER_TARGET_ACTION),
});
element!(HTML_BUTTON_ELEMENT = "HTMLButtonElement": HTML_ELEMENT, mixins [
    &html_button::ATTRIBUTES,
    &forms::BUTTON_OWN,
    &validation::BUTTON_ATTRIBUTES,
], operations &forms::BUTTON_OPERATIONS);
reflect!(html_button for HTML_BUTTON_ELEMENT {
    "disabled" = "disabled": Boolean,
    "formAction" = "formaction": FormAction,
    "formEnctype" = "formenctype": Enumerated(&FORM_ENCTYPE),
    "formMethod" = "formmethod": Enumerated(&FORM_METHOD),
    "formNoValidate" = "formnovalidate": Boolean,
    "formTarget" = "formtarget": Str,
    "name" = "name": Str,
    "value" = "value": Str,
    "popoverTargetAction" = "popovertargetaction": Enumerated(&POPOVER_TARGET_ACTION),
});
static SELECT_OBJECT: Builtin = interface_object(
    "HTMLSelectElement",
    0,
    html_constructor!(HTML_SELECT_ELEMENT),
);

/// `HTMLSelectElement` mit Optionen und Indizes ([`forms`]).
pub(crate) static HTML_SELECT_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_select::ATTRIBUTES,
        &forms::SELECT_OWN,
        &validation::SELECT_ATTRIBUTES,
    ],
    operations: &forms::SELECT_OPERATIONS,
    indexed: Some(&forms::SELECT_INDEXED),
    ..Interface::new("HTMLSelectElement", &SELECT_OBJECT)
};
reflect!(html_select for HTML_SELECT_ELEMENT {
    "disabled" = "disabled": Boolean,
    "multiple" = "multiple": Boolean,
    "name" = "name": Str,
    "required" = "required": Boolean,
    "size" = "size": Unsigned(0),
});
element!(HTML_DATA_LIST_ELEMENT = "HTMLDataListElement": HTML_ELEMENT);
element!(HTML_OPT_GROUP_ELEMENT = "HTMLOptGroupElement": HTML_ELEMENT, html_optgroup {
    "disabled" = "disabled": Boolean,
    "label" = "label": Str,
});
element!(HTML_OPTION_ELEMENT = "HTMLOptionElement": HTML_ELEMENT, mixins [
    &html_option::ATTRIBUTES,
    &forms::OPTION_OWN,
]);
reflect!(html_option for HTML_OPTION_ELEMENT {
    "disabled" = "disabled": Boolean,
    "defaultSelected" = "selected": Boolean,
});
static TEXT_AREA_OBJECT: Builtin = interface_object(
    "HTMLTextAreaElement",
    0,
    html_constructor!(HTML_TEXT_AREA_ELEMENT),
);

/// `HTMLTextAreaElement` mit Wert und Auswahl ([`forms`]).
pub(crate) static HTML_TEXT_AREA_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_textarea::ATTRIBUTES,
        &forms::TEXT_AREA_OWN,
        &validation::TEXT_AREA_ATTRIBUTES,
    ],
    operations: &forms::TEXT_AREA_OPERATIONS,
    ..Interface::new("HTMLTextAreaElement", &TEXT_AREA_OBJECT)
};
reflect!(html_textarea for HTML_TEXT_AREA_ELEMENT {
    "cols" = "cols": PositiveWithFallback(20),
    "dirName" = "dirname": Str,
    "disabled" = "disabled": Boolean,
    "maxLength" = "maxlength": NonNegative(-1),
    "minLength" = "minlength": NonNegative(-1),
    "name" = "name": Str,
    "placeholder" = "placeholder": Str,
    "readOnly" = "readonly": Boolean,
    "required" = "required": Boolean,
    "rows" = "rows": PositiveWithFallback(2),
    "wrap" = "wrap": Str,
});
element!(HTML_OUTPUT_ELEMENT = "HTMLOutputElement": HTML_ELEMENT, mixins [
    &html_output::ATTRIBUTES,
    &token_list::OUTPUT_TOKEN_LISTS,
    &forms::OUTPUT_OWN,
    &validation::OUTPUT_ATTRIBUTES,
], operations &forms::OUTPUT_OPERATIONS);
reflect!(html_output for HTML_OUTPUT_ELEMENT { "name" = "name": Str });
element!(HTML_PROGRESS_ELEMENT = "HTMLProgressElement": HTML_ELEMENT, mixins [&forms::PROGRESS_OWN]);
element!(HTML_METER_ELEMENT = "HTMLMeterElement": HTML_ELEMENT, mixins [&forms::METER_OWN]);
element!(HTML_FIELD_SET_ELEMENT = "HTMLFieldSetElement": HTML_ELEMENT, mixins [
    &html_fieldset::ATTRIBUTES,
    &forms::FIELD_SET_OWN,
    &validation::FIELD_SET_ATTRIBUTES,
], operations &forms::FIELD_SET_OPERATIONS);
reflect!(html_fieldset for HTML_FIELD_SET_ELEMENT {
    "disabled" = "disabled": Boolean,
    "name" = "name": Str,
});
element!(HTML_LEGEND_ELEMENT = "HTMLLegendElement": HTML_ELEMENT, mixins [
    &html_legend::ATTRIBUTES,
    &forms::LEGEND_OWN,
]);
reflect!(html_legend for HTML_LEGEND_ELEMENT { "align" = "align": Str });
element!(HTML_DETAILS_ELEMENT = "HTMLDetailsElement": HTML_ELEMENT, html_details {
    "name" = "name": Str,
    "open" = "open": Boolean,
});
element!(HTML_DIALOG_ELEMENT = "HTMLDialogElement": HTML_ELEMENT, html_dialog { "open" = "open": Boolean });
static SCRIPT_OBJECT: Builtin = interface_object(
    "HTMLScriptElement",
    0,
    html_constructor!(HTML_SCRIPT_ELEMENT),
);

/// `HTMLScriptElement`, mit der statischen Operation `supports()`.
pub(crate) static HTML_SCRIPT_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    mixin_attributes: &[
        &html_script::ATTRIBUTES,
        &SCRIPT_OWN,
        &token_list::SCRIPT_TOKEN_LISTS,
    ],
    static_operations: &SCRIPT_STATIC_OPERATIONS,
    ..Interface::new("HTMLScriptElement", &SCRIPT_OBJECT)
};
reflect!(html_script for HTML_SCRIPT_ELEMENT {
    "type" = "type": Str,
    "src" = "src": UrlKind,
    "noModule" = "nomodule": Boolean,
    "defer" = "defer": Boolean,
    "crossOrigin" = "crossorigin": Enumerated(&CORS),
    "integrity" = "integrity": Str,
    "referrerPolicy" = "referrerpolicy": Enumerated(&REFERRER_POLICY),
    "fetchPriority" = "fetchpriority": Enumerated(&FETCH_PRIORITY),
    "charset" = "charset": Str,
    "event" = "event": Str,
    "htmlFor" = "for": Str,
});
reflect!(html_template for HTML_TEMPLATE_ELEMENT {
    "shadowRootMode" = "shadowrootmode": Enumerated(&SHADOW_ROOT_MODE),
    "shadowRootDelegatesFocus" = "shadowrootdelegatesfocus": Boolean,
    "shadowRootSerializable" = "shadowrootserializable": Boolean,
    "shadowRootSlotAssignment" = "shadowrootslotassignment": Enumerated(&SHADOW_ROOT_SLOT_ASSIGNMENT),
    "shadowRootClonable" = "shadowrootclonable": Boolean,
});
/// Die spiegelnden Attribute von `HTMLTemplateElement`.
pub(crate) static TEMPLATE_MIXINS: [&[Attribute]; 1] = [&html_template::ATTRIBUTES];
element!(HTML_SLOT_ELEMENT = "HTMLSlotElement": HTML_ELEMENT, mixins [&html_slot::ATTRIBUTES],
    operations &super::slots::SLOT_OPERATIONS);
reflect!(html_slot for HTML_SLOT_ELEMENT { "name" = "name": Str });
element!(HTML_CANVAS_ELEMENT = "HTMLCanvasElement": HTML_ELEMENT, html_canvas {
    "width" = "width": Unsigned(300),
    "height" = "height": Unsigned(150),
});
reflect!(html_frameset for HTML_FRAME_SET_ELEMENT {
    "cols" = "cols": Str,
    "rows" = "rows": Str,
});
/// Die Attribute von `HTMLFrameSetElement`: die spiegelnden, dann die
/// Handler aus WindowEventHandlers.
pub(crate) static FRAME_SET_MIXINS: [&[Attribute]; 2] =
    [&html_frameset::ATTRIBUTES, &FRAME_SET_WINDOW];
element!(HTML_FRAME_ELEMENT = "HTMLFrameElement": HTML_ELEMENT, html_frame {
    "name" = "name": Str,
    "scrolling" = "scrolling": Str,
    "src" = "src": UrlKind,
    "frameBorder" = "frameborder": Str,
    "longDesc" = "longdesc": UrlKind,
    "noResize" = "noresize": Boolean,
    "marginHeight" = "marginheight": NullToEmpty,
    "marginWidth" = "marginwidth": NullToEmpty,
});
element!(HTML_DIRECTORY_ELEMENT = "HTMLDirectoryElement": HTML_ELEMENT, html_dir { "compact" = "compact": Boolean });
element!(HTML_FONT_ELEMENT = "HTMLFontElement": HTML_ELEMENT, html_font {
    "color" = "color": NullToEmpty,
    "face" = "face": Str,
    "size" = "size": Str,
});
element!(HTML_MARQUEE_ELEMENT = "HTMLMarqueeElement": HTML_ELEMENT, html_marquee {
    "behavior" = "behavior": Str,
    "bgColor" = "bgcolor": Str,
    "direction" = "direction": Str,
    "height" = "height": Str,
    "hspace" = "hspace": Unsigned(0),
    "scrollAmount" = "scrollamount": Unsigned(6),
    "scrollDelay" = "scrolldelay": Unsigned(85),
    "trueSpeed" = "truespeed": Boolean,
    "vspace" = "vspace": Unsigned(0),
    "width" = "width": Str,
});
element!(HTML_PARAM_ELEMENT = "HTMLParamElement": HTML_ELEMENT, html_param {
    "name" = "name": Str,
    "value" = "value": Str,
    "type" = "type": Str,
    "valueType" = "valuetype": Str,
});
element!(HTML_TITLE_ELEMENT = "HTMLTitleElement": HTML_ELEMENT, mixins [&TITLE_OWN]);
static UNKNOWN_OBJECT: Builtin = interface_object("HTMLUnknownElement", 0, illegal_constructor);

/// `HTMLUnknownElement` hat keinen Konstruktor.
pub(crate) static HTML_UNKNOWN_ELEMENT: Interface = Interface {
    parent: Some(&HTML_ELEMENT),
    ..Interface::new("HTMLUnknownElement", &UNKNOWN_OBJECT)
};

/// Die Schnittstellen dieses Moduls, Eltern vor Kindern, für das Fenster.
pub(crate) static INTERFACES: [&Interface; 67] = [
    &HTML_HTML_ELEMENT,
    &HTML_HEAD_ELEMENT,
    &HTML_TITLE_ELEMENT,
    &HTML_BASE_ELEMENT,
    &HTML_LINK_ELEMENT,
    &HTML_META_ELEMENT,
    &HTML_STYLE_ELEMENT,
    &HTML_HEADING_ELEMENT,
    &HTML_PARAGRAPH_ELEMENT,
    &HTML_HR_ELEMENT,
    &HTML_PRE_ELEMENT,
    &HTML_QUOTE_ELEMENT,
    &HTML_O_LIST_ELEMENT,
    &HTML_U_LIST_ELEMENT,
    &HTML_MENU_ELEMENT,
    &HTML_LI_ELEMENT,
    &HTML_D_LIST_ELEMENT,
    &HTML_DIV_ELEMENT,
    &HTML_ANCHOR_ELEMENT,
    &HTML_DATA_ELEMENT,
    &HTML_TIME_ELEMENT,
    &HTML_SPAN_ELEMENT,
    &HTML_BR_ELEMENT,
    &HTML_MOD_ELEMENT,
    &HTML_PICTURE_ELEMENT,
    &HTML_SOURCE_ELEMENT,
    &HTML_IMAGE_ELEMENT,
    &HTML_I_FRAME_ELEMENT,
    &HTML_EMBED_ELEMENT,
    &HTML_OBJECT_ELEMENT,
    &HTML_MEDIA_ELEMENT,
    &HTML_VIDEO_ELEMENT,
    &HTML_AUDIO_ELEMENT,
    &HTML_TRACK_ELEMENT,
    &HTML_MAP_ELEMENT,
    &HTML_AREA_ELEMENT,
    &HTML_TABLE_ELEMENT,
    &HTML_TABLE_CAPTION_ELEMENT,
    &HTML_TABLE_COL_ELEMENT,
    &HTML_TABLE_SECTION_ELEMENT,
    &HTML_TABLE_ROW_ELEMENT,
    &HTML_TABLE_CELL_ELEMENT,
    &HTML_FORM_ELEMENT,
    &HTML_LABEL_ELEMENT,
    &HTML_INPUT_ELEMENT,
    &HTML_BUTTON_ELEMENT,
    &HTML_SELECT_ELEMENT,
    &HTML_DATA_LIST_ELEMENT,
    &HTML_OPT_GROUP_ELEMENT,
    &HTML_OPTION_ELEMENT,
    &HTML_TEXT_AREA_ELEMENT,
    &HTML_OUTPUT_ELEMENT,
    &HTML_PROGRESS_ELEMENT,
    &HTML_METER_ELEMENT,
    &HTML_FIELD_SET_ELEMENT,
    &HTML_LEGEND_ELEMENT,
    &HTML_DETAILS_ELEMENT,
    &HTML_DIALOG_ELEMENT,
    &HTML_SCRIPT_ELEMENT,
    &HTML_SLOT_ELEMENT,
    &HTML_CANVAS_ELEMENT,
    &HTML_FRAME_ELEMENT,
    &HTML_DIRECTORY_ELEMENT,
    &HTML_FONT_ELEMENT,
    &HTML_MARQUEE_ELEMENT,
    &HTML_PARAM_ELEMENT,
    &HTML_UNKNOWN_ELEMENT,
];

/// Die Schnittstelle eines Elements im HTML-Namensraum mit dem lokalen
/// Namen `name` (HTML, *element interface*).
pub(crate) fn html_interface(name: &DomString) -> &'static Interface {
    match name.to_string_lossy().as_str() {
        "a" => &HTML_ANCHOR_ELEMENT,
        "area" => &HTML_AREA_ELEMENT,
        "audio" => &HTML_AUDIO_ELEMENT,
        "base" => &HTML_BASE_ELEMENT,
        "body" => &HTML_BODY_ELEMENT,
        "br" => &HTML_BR_ELEMENT,
        "button" => &HTML_BUTTON_ELEMENT,
        "canvas" => &HTML_CANVAS_ELEMENT,
        "caption" => &HTML_TABLE_CAPTION_ELEMENT,
        "col" | "colgroup" => &HTML_TABLE_COL_ELEMENT,
        "data" => &HTML_DATA_ELEMENT,
        "datalist" => &HTML_DATA_LIST_ELEMENT,
        "del" | "ins" => &HTML_MOD_ELEMENT,
        "details" => &HTML_DETAILS_ELEMENT,
        "dialog" => &HTML_DIALOG_ELEMENT,
        "dir" => &HTML_DIRECTORY_ELEMENT,
        "div" => &HTML_DIV_ELEMENT,
        "dl" => &HTML_D_LIST_ELEMENT,
        "embed" => &HTML_EMBED_ELEMENT,
        "fieldset" => &HTML_FIELD_SET_ELEMENT,
        "font" => &HTML_FONT_ELEMENT,
        "form" => &HTML_FORM_ELEMENT,
        "frame" => &HTML_FRAME_ELEMENT,
        "frameset" => &HTML_FRAME_SET_ELEMENT,
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &HTML_HEADING_ELEMENT,
        "head" => &HTML_HEAD_ELEMENT,
        "hr" => &HTML_HR_ELEMENT,
        "html" => &HTML_HTML_ELEMENT,
        "iframe" => &HTML_I_FRAME_ELEMENT,
        "img" => &HTML_IMAGE_ELEMENT,
        "input" => &HTML_INPUT_ELEMENT,
        "label" => &HTML_LABEL_ELEMENT,
        "legend" => &HTML_LEGEND_ELEMENT,
        "li" => &HTML_LI_ELEMENT,
        "link" => &HTML_LINK_ELEMENT,
        "map" => &HTML_MAP_ELEMENT,
        "marquee" => &HTML_MARQUEE_ELEMENT,
        "menu" => &HTML_MENU_ELEMENT,
        "meta" => &HTML_META_ELEMENT,
        "meter" => &HTML_METER_ELEMENT,
        "object" => &HTML_OBJECT_ELEMENT,
        "ol" => &HTML_O_LIST_ELEMENT,
        "optgroup" => &HTML_OPT_GROUP_ELEMENT,
        "option" => &HTML_OPTION_ELEMENT,
        "output" => &HTML_OUTPUT_ELEMENT,
        "p" => &HTML_PARAGRAPH_ELEMENT,
        "param" => &HTML_PARAM_ELEMENT,
        "picture" => &HTML_PICTURE_ELEMENT,
        "pre" | "listing" | "xmp" => &HTML_PRE_ELEMENT,
        "progress" => &HTML_PROGRESS_ELEMENT,
        "blockquote" | "q" => &HTML_QUOTE_ELEMENT,
        "script" => &HTML_SCRIPT_ELEMENT,
        "select" => &HTML_SELECT_ELEMENT,
        "slot" => &HTML_SLOT_ELEMENT,
        "source" => &HTML_SOURCE_ELEMENT,
        "span" => &HTML_SPAN_ELEMENT,
        "style" => &HTML_STYLE_ELEMENT,
        "table" => &HTML_TABLE_ELEMENT,
        "tbody" | "tfoot" | "thead" => &HTML_TABLE_SECTION_ELEMENT,
        "td" | "th" => &HTML_TABLE_CELL_ELEMENT,
        "template" => &HTML_TEMPLATE_ELEMENT,
        "textarea" => &HTML_TEXT_AREA_ELEMENT,
        "time" => &HTML_TIME_ELEMENT,
        "title" => &HTML_TITLE_ELEMENT,
        "tr" => &HTML_TABLE_ROW_ELEMENT,
        "track" => &HTML_TRACK_ELEMENT,
        "ul" => &HTML_U_LIST_ELEMENT,
        "video" => &HTML_VIDEO_ELEMENT,
        // Die Elemente, deren Schnittstelle `HTMLElement` ist, mit den
        // veralteten aus Abschnitt 16.3.
        "abbr" | "acronym" | "address" | "article" | "aside" | "b" | "basefont" | "bdi" | "bdo"
        | "big" | "center" | "cite" | "code" | "dd" | "dfn" | "dt" | "em" | "figcaption"
        | "figure" | "footer" | "header" | "hgroup" | "i" | "kbd" | "main" | "mark" | "nav"
        | "nobr" | "noembed" | "noframes" | "noscript" | "plaintext" | "rb" | "rp" | "rt"
        | "rtc" | "ruby" | "s" | "samp" | "search" | "section" | "small" | "strike" | "strong"
        | "sub" | "summary" | "sup" | "tt" | "u" | "var" | "wbr" => &HTML_ELEMENT,
        _ if is_valid_custom_element_name(name) => &HTML_ELEMENT,
        _ => &HTML_UNKNOWN_ELEMENT,
    }
}

/// *valid custom element name* (HTML, Abschnitt 4.13.2) nach mb-dom: ein
/// gültiger lokaler Name für ein Element, der mit einem
/// ASCII-Kleinbuchstaben beginnt, keinen ASCII-Großbuchstaben enthält,
/// einen Bindestrich hat und keiner der vorbehaltenen Namen aus SVG und
/// MathML ist.
pub(crate) fn is_valid_custom_element_name(name: &DomString) -> bool {
    mb_dom::is_valid_custom_element_name(&name.code_units().collect::<Vec<u16>>())
}

// HTMLElement

/// `hidden`: *false* ohne Attribut, `"until-found"` im Zustand *hidden
/// until found*, sonst *true*.
fn get_hidden<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    match attribute_value(agent, &host, node, "hidden")? {
        None => Ok(boolean(agent, scope, false)),
        Some(value) if value.to_string_lossy().eq_ignore_ascii_case("until-found") => {
            str_value(agent, scope, "until-found")
        }
        Some(_) => Ok(boolean(agent, scope, true)),
    }
}

/// Was der Setter von `hidden` mit dem Attribut tut.
enum Hidden {
    Remove,
    Empty,
    UntilFound,
}

/// `hidden = value` mit dem Typ `(boolean or unrestricted double or
/// DOMString)?`: `"until-found"` (ohne Unterschied der ASCII-Groß- und
/// Kleinschreibung) setzt diesen Wert; *null*, *false*, 0, NaN und die
/// leere Zeichenkette entfernen das Attribut, alles andere setzt es leer.
fn set_hidden<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let simple = match agent.heap().get(value).kind() {
        ValueKind::Undefined | ValueKind::Null | ValueKind::Boolean(false) => Some(Hidden::Remove),
        ValueKind::Boolean(true) => Some(Hidden::Empty),
        ValueKind::Number(number) if number == 0.0 || number.is_nan() => Some(Hidden::Remove),
        ValueKind::Number(_) => Some(Hidden::Empty),
        _ => None,
    };
    let state = match simple {
        Some(state) => state,
        None => {
            let text = to_dom_string(agent, scope, value)?;
            if text.is_empty() {
                Hidden::Remove
            } else if text.to_string_lossy().eq_ignore_ascii_case("until-found") {
                Hidden::UntilFound
            } else {
                Hidden::Empty
            }
        }
    };
    match state {
        Hidden::Remove => remove_attribute_value(agent, scope, &host, node, "hidden")?,
        Hidden::Empty => {
            set_attribute_value(agent, scope, &host, node, "hidden", DomString::default())?;
        }
        Hidden::UntilFound => set_attribute_value(
            agent,
            scope,
            &host,
            node,
            "hidden",
            DomString::from("until-found"),
        )?,
    }
    Ok(idl::undefined(agent, scope))
}

/// `translate`: ob der *translation mode* des Elements *translate-enabled*
/// ist. `yes` und das leere Attribut schalten ihn ein, `no` aus, sonst gilt
/// der des Elternelements, ganz oben eingeschaltet.
fn get_translate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, mut node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    loop {
        if let Some(value) = attribute_value(agent, &host, node, "translate")? {
            let text = value.to_string_lossy();
            if text.is_empty() || text.eq_ignore_ascii_case("yes") {
                return Ok(boolean(agent, scope, true));
            }
            if text.eq_ignore_ascii_case("no") {
                return Ok(boolean(agent, scope, false));
            }
        }
        let parent = {
            let document = host.document.borrow();
            document
                .parent(node)
                .filter(|&parent| document.kind(parent) == Some(NodeKind::Element))
        };
        match parent {
            Some(parent) => node = parent,
            None => return Ok(boolean(agent, scope, true)),
        }
    }
}

/// `translate = value`: `yes` oder `no`.
fn set_translate<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let text = if idl::to_boolean(agent, value) {
        "yes"
    } else {
        "no"
    };
    set_attribute_value(
        agent,
        scope,
        &host,
        node,
        "translate",
        DomString::from(text),
    )?;
    Ok(idl::undefined(agent, scope))
}

/// Ob `tabIndex` ohne gültiges Attribut 0 ist: für `a`, `area`, `button`,
/// `frame`, `iframe`, `input`, `object`, `select`, `textarea` und das
/// `summary`, das für sein `details` steht (*summary for its parent
/// details*: das erste `summary`-Kind). Sonst ist es −1.
fn focusable_by_default(host: &WindowHost, node: NodeId) -> bool {
    const FOCUSABLE: [&str; 9] = [
        "a", "area", "button", "frame", "iframe", "input", "object", "select", "textarea",
    ];
    let document = host.document.borrow();
    let Some(element) = document.element(node) else {
        return false;
    };
    if FOCUSABLE.iter().any(|name| element.is_html(name)) {
        return true;
    }
    if !element.is_html("summary") {
        return false;
    }
    let Some(parent) = document.parent(node) else {
        return false;
    };
    if !document
        .element(parent)
        .is_some_and(|parent| parent.is_html("details"))
    {
        return false;
    }
    document.children(parent).find(|&child| {
        document
            .element(child)
            .is_some_and(|child| child.is_html("summary"))
    }) == Some(node)
}

/// `tabIndex`: spiegelt `tabindex` als `long`, ohne gültigen Wert 0 oder
/// −1 ([`focusable_by_default`]).
fn get_tab_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    let value = attribute_value(agent, &host, node, "tabindex")?;
    let parsed = value
        .as_ref()
        .and_then(parse_integer)
        .and_then(|value| i32::try_from(value).ok());
    let value = match parsed {
        Some(value) => value,
        None => {
            // Die Suche nach dem ersten `summary` geht über die
            // Geschwister.
            let parent = host.document.borrow().parent(node);
            if let Some(parent) = parent {
                let document = host.document.borrow();
                measure(agent, |work| document.measure_children(parent, work))?;
            }
            if focusable_by_default(&host, node) {
                0
            } else {
                -1
            }
        }
    };
    Ok(number(agent, scope, f64::from(value)))
}

/// `tabIndex = value`
fn set_tab_index<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_long(agent, scope, value, idl::Integer::Wrap)?;
    let text = DomString::from(value.to_string().as_str());
    set_attribute_value(agent, scope, &host, node, "tabindex", text)?;
    Ok(idl::undefined(agent, scope))
}

// `text` an `title`, `a` und `script`

/// Der Getter von `text`: der *child text content* (`title`, `script`)
/// oder der *descendant text content* (`a`).
fn text_of<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    descendants: bool,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    let text = {
        let document = host.document.borrow();
        if descendants {
            measure(agent, |work| document.measure_tree(node, work))?;
            document.descendant_text_content(node)
        } else {
            measure(agent, |work| document.measure_children(node, work))?;
            document.child_text_content(node)
        }
    };
    dom_string_value(agent, scope, &text)
}

/// Der Setter von `text`: *string replace all*, wie `textContent`.
fn set_text_of<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    replace_all(agent, scope, &host, node, value)?;
    Ok(idl::undefined(agent, scope))
}

/// *string replace all* mit `value` in `node`.
pub(crate) fn replace_all(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    node: NodeId,
    value: DomString,
) -> Completion<()> {
    charge_mutation(agent, &host.document.borrow(), node, Some(node))?;
    host.document.borrow_mut().set_text_content(node, value);
    finish_mutation(agent, scope, host)
}

fn get_title_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    text_of(agent, scope, call, &HTML_TITLE_ELEMENT, false)
}

fn set_title_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set_text_of(agent, scope, call, &HTML_TITLE_ELEMENT)
}

static TITLE_TEXT_GETTER: Builtin = entry("get text", 0, get_title_text);
static TITLE_TEXT_SETTER: Builtin = entry("set text", 1, ce_reactions!(set_title_text));
static TITLE_OWN: [Attribute; 1] = [Attribute::writable(
    "text",
    &TITLE_TEXT_GETTER,
    &TITLE_TEXT_SETTER,
)];

fn get_anchor_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    text_of(agent, scope, call, &HTML_ANCHOR_ELEMENT, true)
}

fn set_anchor_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set_text_of(agent, scope, call, &HTML_ANCHOR_ELEMENT)
}

static ANCHOR_TEXT_GETTER: Builtin = entry("get text", 0, get_anchor_text);
static ANCHOR_TEXT_SETTER: Builtin = entry("set text", 1, ce_reactions!(set_anchor_text));
static ANCHOR_OWN: [Attribute; 1] = [Attribute::writable(
    "text",
    &ANCHOR_TEXT_GETTER,
    &ANCHOR_TEXT_SETTER,
)];

// HTMLScriptElement

fn get_script_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    text_of(agent, scope, call, &HTML_SCRIPT_ELEMENT, false)
}

fn set_script_text<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    set_text_of(agent, scope, call, &HTML_SCRIPT_ELEMENT)
}

/// `async`: *true* mit *force async* oder dem Attribut `async`.
fn get_async<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_SCRIPT_ELEMENT)?;
    let forced = host
        .document
        .borrow()
        .script_flags(node)
        .is_some_and(|flags| flags.force_async);
    let present = forced || attribute_value(agent, &host, node, "async")?.is_some();
    Ok(boolean(agent, scope, present))
}

/// `async = value`: macht *force async* falsch und setzt oder entfernt das
/// Attribut.
fn set_async<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_SCRIPT_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_boolean(agent, value);
    {
        let mut document = host.document.borrow_mut();
        if let Some(flags) = document.script_flags(node) {
            let flags = mb_dom::ScriptFlags {
                force_async: false,
                ..flags
            };
            document.set_script_flags(node, flags);
        }
    }
    if value {
        set_attribute_value(agent, scope, &host, node, "async", DomString::default())?;
    } else {
        remove_attribute_value(agent, scope, &host, node, "async")?;
    }
    Ok(idl::undefined(agent, scope))
}

/// `HTMLScriptElement.supports(type)`: die Arten von Skripten, die
/// `mb-web` ausführt. Regeln für Spekulation (`speculationrules`) gibt es
/// nicht.
fn supports<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    let supported = value == "classic" || value == "module" || value == "importmap";
    Ok(boolean(agent, scope, supported))
}

static SCRIPT_TEXT_GETTER: Builtin = entry("get text", 0, get_script_text);
static SCRIPT_TEXT_SETTER: Builtin = entry("set text", 1, ce_reactions!(set_script_text));
static ASYNC_GETTER: Builtin = entry("get async", 0, get_async);
static ASYNC_SETTER: Builtin = entry("set async", 1, ce_reactions!(set_async));
static SCRIPT_OWN: [Attribute; 2] = [
    Attribute::writable("async", &ASYNC_GETTER, &ASYNC_SETTER),
    Attribute::writable("text", &SCRIPT_TEXT_GETTER, &SCRIPT_TEXT_SETTER),
];

static SCRIPT_STATIC_OPERATIONS: [Builtin; 1] = [entry("supports", 1, supports)];

// HTMLBaseElement

/// `href` an `base`: der Wert gegen die *fallback base URL* des Dokuments
/// aufgelöst ([`WindowHost::fallback_base_url`]); lässt er sich nicht
/// lesen, er selbst.
fn get_base_href<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_BASE_ELEMENT)?;
    let value = attribute_value(agent, &host, node, "href")?.unwrap_or_default();
    let fallback = host.fallback_base_url(node);
    let url = Url::parse_with_encoding(
        &value.to_string_lossy(),
        Some(&fallback),
        host.encoding_of(node),
    );
    match url {
        Ok(url) => str_value(agent, scope, &url.serialize(false)),
        Err(_) => dom_string_value(agent, scope, &value),
    }
}

/// `href = value` an `base`: setzt das Attribut.
fn set_base_href<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, &HTML_BASE_ELEMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_usv_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, value)?;
    let value = DomString::from_code_units(&units);
    set_attribute_value(agent, scope, &host, node, "href", value)?;
    Ok(idl::undefined(agent, scope))
}

static BASE_HREF_GETTER: Builtin = entry("get href", 0, get_base_href);
static BASE_HREF_SETTER: Builtin = entry("set href", 1, ce_reactions!(set_base_href));
static BASE_OWN: [Attribute; 1] = [Attribute::writable(
    "href",
    &BASE_HREF_GETTER,
    &BASE_HREF_SETTER,
)];

// HTMLHyperlinkElementUtils an `a` und `area` (HTML, Abschnitt 4.6.5)

const HREF: u8 = 0;
const ORIGIN: u8 = 1;
const PROTOCOL: u8 = 2;
const USERNAME: u8 = 3;
const PASSWORD: u8 = 4;
const HOST: u8 = 5;
const HOSTNAME: u8 = 6;
const PORT: u8 = 7;
const PATHNAME: u8 = 8;
const SEARCH: u8 = 9;
const HASH: u8 = 10;

/// `HTMLAreaElement` für `AREA`, sonst `HTMLAnchorElement`.
fn hyperlink_interface(area: bool) -> &'static Interface {
    if area {
        &HTML_AREA_ELEMENT
    } else {
        &HTML_ANCHOR_ELEMENT
    }
}

/// Der Getter eines Teils der URL (*reinitialize url*, dann der Teil). Ohne
/// URL gibt `href` den Wert des Attributs oder die leere Zeichenkette,
/// `protocol` einen Doppelpunkt und jeder andere Teil die leere
/// Zeichenkette.
fn get_url_part<'s, const AREA: bool, const PART: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, hyperlink_interface(AREA))?;
    let value = attribute_value(agent, &host, node, "href")?;
    let url = value.as_ref().and_then(|value| resolve(&host, node, value));
    let Some(url) = url else {
        return match PART {
            HREF => dom_string_value(agent, scope, &value.unwrap_or_default()),
            PROTOCOL => str_value(agent, scope, ":"),
            _ => str_value(agent, scope, ""),
        };
    };
    let text = match PART {
        HREF => url.href(),
        ORIGIN => url.origin().to_string(),
        PROTOCOL => url.protocol(),
        USERNAME => url.username().to_owned(),
        PASSWORD => url.password().to_owned(),
        HOST => url.host_string(),
        HOSTNAME => url.hostname(),
        PORT => url.port_string(),
        PATHNAME => url.pathname(),
        SEARCH => url.search(),
        _ => url.hash(),
    };
    str_value(agent, scope, &text)
}

/// Der Setter eines Teils der URL: `href` setzt das Attribut. Für die
/// übrigen Teile geschieht ohne URL nichts, ebenso für `username`,
/// `password` und `port`, wenn die URL sie nicht haben kann, und für
/// `host`, `hostname` und `pathname` bei undurchsichtigem Pfad; das
/// Attribut bleibt dann, wie es ist, auch relativ. Sonst ändert der Setter
/// die URL wie der von `URL` und schreibt sie zurück (*update href*).
fn set_url_part<'s, const AREA: bool, const PART: u8>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, hyperlink_interface(AREA))?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = idl::to_usv_string(agent, scope, value)?;
    let units = idl::string_units_charged(agent, value)?;
    let value = DomString::from_code_units(&units);
    if PART == HREF {
        set_attribute_value(agent, scope, &host, node, "href", value)?;
        return Ok(idl::undefined(agent, scope));
    }
    let current = attribute_value(agent, &host, node, "href")?;
    let Some(mut url) = current
        .as_ref()
        .and_then(|current| resolve(&host, node, current))
    else {
        return Ok(idl::undefined(agent, scope));
    };
    let unchanged = match PART {
        USERNAME | PASSWORD | PORT => url.cannot_have_username_password_port(),
        HOST | HOSTNAME | PATHNAME => url.has_opaque_path(),
        _ => false,
    };
    if unchanged {
        return Ok(idl::undefined(agent, scope));
    }
    let text = value.to_string_lossy();
    match PART {
        PROTOCOL => url.set_protocol(&text),
        USERNAME => url.set_username(&text),
        PASSWORD => url.set_password(&text),
        HOST => url.set_host(&text),
        HOSTNAME => url.set_hostname(&text),
        PORT => url.set_port(&text),
        PATHNAME => url.set_pathname(&text),
        SEARCH => url.set_search(&text),
        _ => url.set_hash(&text),
    }
    let href = DomString::from(url.href().as_str());
    set_attribute_value(agent, scope, &host, node, "href", href)?;
    Ok(idl::undefined(agent, scope))
}

/// Die Attribute aus HTMLHyperlinkElementUtils für `a` (`false`) oder
/// `area` (`true`) im Modul `$module`, dazu `toString()`.
macro_rules! hyperlink {
    ($module:ident, $area:literal) => {
        mod $module {
            use super::*;

            static GETTERS: [Builtin; 11] = [
                entry("get href", 0, get_url_part::<$area, HREF>),
                entry("get origin", 0, get_url_part::<$area, ORIGIN>),
                entry("get protocol", 0, get_url_part::<$area, PROTOCOL>),
                entry("get username", 0, get_url_part::<$area, USERNAME>),
                entry("get password", 0, get_url_part::<$area, PASSWORD>),
                entry("get host", 0, get_url_part::<$area, HOST>),
                entry("get hostname", 0, get_url_part::<$area, HOSTNAME>),
                entry("get port", 0, get_url_part::<$area, PORT>),
                entry("get pathname", 0, get_url_part::<$area, PATHNAME>),
                entry("get search", 0, get_url_part::<$area, SEARCH>),
                entry("get hash", 0, get_url_part::<$area, HASH>),
            ];

            static SETTERS: [Builtin; 10] = [
                entry("set href", 1, ce_reactions!(set_url_part::<$area, HREF>)),
                entry(
                    "set protocol",
                    1,
                    ce_reactions!(set_url_part::<$area, PROTOCOL>),
                ),
                entry(
                    "set username",
                    1,
                    ce_reactions!(set_url_part::<$area, USERNAME>),
                ),
                entry(
                    "set password",
                    1,
                    ce_reactions!(set_url_part::<$area, PASSWORD>),
                ),
                entry("set host", 1, ce_reactions!(set_url_part::<$area, HOST>)),
                entry(
                    "set hostname",
                    1,
                    ce_reactions!(set_url_part::<$area, HOSTNAME>),
                ),
                entry("set port", 1, ce_reactions!(set_url_part::<$area, PORT>)),
                entry(
                    "set pathname",
                    1,
                    ce_reactions!(set_url_part::<$area, PATHNAME>),
                ),
                entry(
                    "set search",
                    1,
                    ce_reactions!(set_url_part::<$area, SEARCH>),
                ),
                entry("set hash", 1, ce_reactions!(set_url_part::<$area, HASH>)),
            ];

            pub(crate) static ATTRIBUTES: [Attribute; 11] = [
                Attribute::writable("href", &GETTERS[0], &SETTERS[0]),
                Attribute::readonly("origin", &GETTERS[1]),
                Attribute::writable("protocol", &GETTERS[2], &SETTERS[1]),
                Attribute::writable("username", &GETTERS[3], &SETTERS[2]),
                Attribute::writable("password", &GETTERS[4], &SETTERS[3]),
                Attribute::writable("host", &GETTERS[5], &SETTERS[4]),
                Attribute::writable("hostname", &GETTERS[6], &SETTERS[5]),
                Attribute::writable("port", &GETTERS[7], &SETTERS[6]),
                Attribute::writable("pathname", &GETTERS[8], &SETTERS[7]),
                Attribute::writable("search", &GETTERS[9], &SETTERS[8]),
                Attribute::writable("hash", &GETTERS[10], &SETTERS[9]),
            ];

            /// `toString()`, der *stringifier*: wie der Getter von `href`.
            pub(crate) static OPERATIONS: [Builtin; 1] =
                [entry("toString", 0, get_url_part::<$area, HREF>)];
        }
    };
}

hyperlink!(anchor_url, false);
hyperlink!(area_url, true);

// `dir` und die veralteten Farben am Dokument (HTML, Abschnitte 3.1.3 und
// 16.3)

/// Die Attribute von `body`, die `fgColor`, `linkColor`, `vlinkColor`,
/// `alinkColor` und `bgColor` am Dokument spiegeln.
const DOCUMENT_COLORS: [&str; 5] = ["text", "link", "vlink", "alink", "bgcolor"];

/// Das `body`-Element des Dokuments, wenn es ein `body` und kein
/// `frameset` ist.
fn body_element(agent: &Agent, host: &WindowHost, this: NodeId) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    charge_top_level(agent, &document, this)?;
    Ok(document.body(this).filter(|&body| {
        document
            .element(body)
            .is_some_and(|element| element.is_html("body"))
    }))
}

/// Der Getter einer Farbe am Dokument: das Attribut des `body`, ohne
/// `body` die leere Zeichenkette.
fn get_document_color<'s, const COLOR: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    let value = match body_element(agent, &host, this)? {
        Some(body) => attribute_value(agent, &host, body, DOCUMENT_COLORS[COLOR])?,
        None => None,
    };
    dom_string_value(agent, scope, &value.unwrap_or_default())
}

/// Der Setter einer Farbe am Dokument (`[LegacyNullToEmptyString]`): setzt
/// das Attribut des `body`; ohne `body` geschieht nichts.
fn set_document_color<'s, const COLOR: usize>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string_null_empty(agent, scope, value)?;
    if let Some(body) = body_element(agent, &host, this)? {
        set_attribute_value(agent, scope, &host, body, DOCUMENT_COLORS[COLOR], value)?;
    }
    Ok(idl::undefined(agent, scope))
}

/// Das `html`-Element des Dokuments.
fn html_root(agent: &Agent, host: &WindowHost, this: NodeId) -> Completion<Option<NodeId>> {
    let document = host.document.borrow();
    charge_top_level(agent, &document, this)?;
    Ok(document.html_element(this))
}

/// `document.dir`: spiegelt `dir` am `html`-Element, ohne es die leere
/// Zeichenkette.
fn get_document_dir<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    let state = match html_root(agent, &host, this)? {
        Some(html) => DIR.state(attribute_value(agent, &host, html, "dir")?.as_ref()),
        None => None,
    };
    str_value(agent, scope, state.unwrap_or_default())
}

/// `document.dir = value`: setzt `dir` am `html`-Element, ohne es nichts.
fn set_document_dir<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
) -> Completion<Local<'s>> {
    let (host, this) = this_node(agent, scope, call, &DOCUMENT)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let value = to_dom_string(agent, scope, value)?;
    if let Some(html) = html_root(agent, &host, this)? {
        set_attribute_value(agent, scope, &host, html, "dir", value)?;
    }
    Ok(idl::undefined(agent, scope))
}

static DOCUMENT_GETTERS: [Builtin; 6] = [
    entry("get dir", 0, get_document_dir),
    entry("get fgColor", 0, get_document_color::<0>),
    entry("get linkColor", 0, get_document_color::<1>),
    entry("get vlinkColor", 0, get_document_color::<2>),
    entry("get alinkColor", 0, get_document_color::<3>),
    entry("get bgColor", 0, get_document_color::<4>),
];

static DOCUMENT_SETTERS: [Builtin; 6] = [
    entry("set dir", 1, ce_reactions!(set_document_dir)),
    entry("set fgColor", 1, ce_reactions!(set_document_color::<0>)),
    entry("set linkColor", 1, ce_reactions!(set_document_color::<1>)),
    entry("set vlinkColor", 1, ce_reactions!(set_document_color::<2>)),
    entry("set alinkColor", 1, ce_reactions!(set_document_color::<3>)),
    entry("set bgColor", 1, ce_reactions!(set_document_color::<4>)),
];

/// `dir`, `fgColor`, `linkColor`, `vlinkColor`, `alinkColor` und `bgColor`
/// an `Document`.
pub(crate) static DOCUMENT_ATTRIBUTES: [Attribute; 6] = [
    Attribute::writable("dir", &DOCUMENT_GETTERS[0], &DOCUMENT_SETTERS[0]),
    Attribute::writable("fgColor", &DOCUMENT_GETTERS[1], &DOCUMENT_SETTERS[1]),
    Attribute::writable("linkColor", &DOCUMENT_GETTERS[2], &DOCUMENT_SETTERS[2]),
    Attribute::writable("vlinkColor", &DOCUMENT_GETTERS[3], &DOCUMENT_SETTERS[3]),
    Attribute::writable("alinkColor", &DOCUMENT_GETTERS[4], &DOCUMENT_SETTERS[4]),
    Attribute::writable("bgColor", &DOCUMENT_GETTERS[5], &DOCUMENT_SETTERS[5]),
];
