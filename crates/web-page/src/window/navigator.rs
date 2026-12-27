//! Window-local identity supplied by the embedder before page code runs.

use super::WindowProxy;
use crate::Error;
use js_engine::{Args, Attributes, Context, Descriptor, Function, Gc, JsResult, Lease, Object,
    Symbol, Value, cell, constant, getter};
use web_protocol::{Identity, IdentityError};

/// Effective navigator values for one window, independent of HTTP headers.
///
/// The default for standalone pages is `Vanadium`, `Linux x86_64` and `en-US`.
/// Browsers supply their own defaults and resolve overrides before loading.
///
/// ```
/// use web_page::NavigatorIdentity;
/// let identity = NavigatorIdentity::new("Browser", "Linux", &["fr", "en"])?;
/// assert_eq!(identity.languages()[0], "fr");
/// # Ok::<(), web_page::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NavigatorIdentity<'a> {
    user_agent: &'a str,
    platform: &'a str,
    languages: &'a [&'a str],
}

impl Default for NavigatorIdentity<'_> {
    fn default() -> Self {
        Self { user_agent: "Vanadium", platform: "Linux x86_64", languages: &["en-US"] }
    }
}

impl<'a> NavigatorIdentity<'a> {
    /// Validate a user agent, platform and ordered language preferences.
    ///
    /// # Errors
    /// Returns [`Error::Failed`] for empty strings, control characters or an
    /// empty list. Returns [`Error::Limit`] above 32 languages or the UTF-8
    /// byte limits of 4096 for user agent, 256 for platform and 128 per language.
    pub fn new(user_agent: &'a str, platform: &'a str, languages: &'a [&'a str]) -> Result<Self, Error> {
        Identity::validate(user_agent, platform, languages).map_err(|error| match error {
            IdentityError::Limit => Error::Limit,
            IdentityError::InvalidValue | IdentityError::MissingLanguage => Error::Failed(error.message()),
        })?;
        Ok(Self { user_agent, platform, languages })
    }

    /// Value of `navigator.userAgent`.
    pub fn user_agent(self) -> &'a str { self.user_agent }

    /// Value of `navigator.platform`.
    pub fn platform(self) -> &'a str { self.platform }

    /// Preferred languages, with `navigator.language` first.
    pub fn languages(self) -> &'a [&'a str] { self.languages }
}

cell! { struct Navigator: Object { user_agent: Value, platform: Value, languages: Value } }

fn receiver(cx: &Context, value: Value) -> JsResult<Lease<Navigator>> {
    value.downcast::<Navigator>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn current(cx: &Context) -> Value {
    cx.global_this().downcast::<WindowProxy>().and_then(Gc::borrow)
        .expect("the window realm traces its proxy").navigator.get()
}

fn navigator(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.this();
    if !value.same_bits(cx.global_this()) && !value.same_bits(cx.global())
        && !value.same_bits(Value::undefined()) && !value.same_bits(Value::null()) {
        return Err(cx.type_error("Illegal invocation"));
    }
    Ok(current(cx))
}

fn define(cx: &Context, object: Value, name: &str, value: Value, attrs: Attributes) -> JsResult<()> {
    if !cx.define_property(object, cx.key(name)?, Descriptor::data(value, attrs))? {
        return Err(cx.type_error("Cannot define navigator property"));
    }
    Ok(())
}

fn frozen_languages(cx: &Context, languages: &[&str]) -> JsResult<Value> {
    let array = cx.array()?;
    for (index, text) in languages.iter().enumerate() {
        cx.poll()?;
        define(cx, array, &index.to_string(), cx.string(text)?, Attributes::ENUMERABLE)?;
    }
    define(cx, array, "length", Value::number(languages.len() as f64), Attributes::CONSTANT)?;
    if !cx.prevent_extensions(array)? { return Err(cx.type_error("Cannot freeze languages")); }
    Ok(array)
}

fn unchanged(cx: &Context, array: Value, languages: &[&str]) -> JsResult<bool> {
    if cx.get(array, cx.key("length")?)?.as_number() != Some(languages.len() as f64) { return Ok(false); }
    for (index, text) in languages.iter().enumerate() {
        cx.poll()?;
        let item = cx.get(array, cx.key(&index.to_string())?)?;
        if !cx.with_str(item, |units| units.iter().copied().eq(text.encode_utf16()))? { return Ok(false); }
    }
    Ok(true)
}

pub(crate) fn update(cx: &Context, identity: NavigatorIdentity<'_>) -> JsResult<()> {
    cx.poll()?;
    let target = receiver(cx, current(cx))?;
    let user_agent = cx.string(identity.user_agent)?;
    let platform = cx.string(identity.platform)?;
    let old = target.languages.get();
    let languages = if unchanged(cx, old, identity.languages)? { old } else { frozen_languages(cx, identity.languages)? };
    cx.poll()?;
    target.user_agent.set(user_agent);
    target.platform.set(platform);
    target.languages.set(languages);
    Ok(())
}

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

pub(super) fn install(cx: &Context, identity: NavigatorIdentity<'_>) -> JsResult<Value> {
    let proto = cx.object()?;
    let ctor = cx.native_function(|cx, _| Err(cx.type_error("Illegal constructor")), &[])?;
    ctor.downcast::<Function>().and_then(Gc::borrow).expect("native function").constructible.set(true);
    cx.name_function(ctor, "Navigator", 0)?;
    define(cx, ctor, "prototype", proto, Attributes::CONSTANT)?;
    define(cx, proto, "constructor", ctor, Attributes::METHOD)?;
    define(cx, cx.global(), "Navigator", ctor, Attributes::METHOD)?;
    cx.install(proto, &[
        constant(Symbol::ToStringTag, "Navigator"),
        getter("userAgent", |cx, a| Ok(receiver(cx, a.this())?.user_agent.get())).attributes(PROPERTY),
        getter("platform", |cx, a| Ok(receiver(cx, a.this())?.platform.get())).attributes(PROPERTY),
        getter("language", |cx, a| cx.get(receiver(cx, a.this())?.languages.get(), cx.key("0")?)).attributes(PROPERTY),
        getter("languages", |cx, a| Ok(receiver(cx, a.this())?.languages.get())).attributes(PROPERTY),
    ])?;
    cx.install(cx.global(), &[getter("navigator", navigator).attributes(PROPERTY)])?;
    let object = Navigator::new(cx.object_base(proto, None)?, cx.string(identity.user_agent)?,
        cx.string(identity.platform)?, frozen_languages(cx, identity.languages)?);
    Ok(cx.heap().try_alloc(object)?.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_preserves_identity_diagnostics_and_resource_limits() {
        for (languages, reason) in [
            (&[][..], IdentityError::MissingLanguage),
            (&["fr", ""][..], IdentityError::InvalidValue),
        ] {
            let result = NavigatorIdentity::new("A", "B", languages);
            assert_eq!(result, Err(Error::Failed(reason.message())), "{reason:?}");
            assert_eq!(reason.to_string(), reason.message(), "{reason:?}");
        }
        assert_eq!(NavigatorIdentity::new("A", "B", &["fr"; 33]), Err(Error::Limit));
    }
}
