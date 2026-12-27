use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Error, Result};

use crate::values::{Distance, LengthKind, SpecifiedLength, length};
use crate::{Color, ComputedColor, Declaration, Property, Viewport, color, edge_values};

/// An edge with its used color and its width before device snapping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Border {
    pub color: Color,
    pub width: f64,
}

impl Border {
    /// Width in device pixels after CSS border snapping at a positive scale.
    pub fn device_width(self, scale: u32) -> f64 {
        if self.width <= 0.0 || scale == 0 { 0.0 } else { (self.width * f64::from(scale)).floor().max(1.0) }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Ink {
    #[default]
    Current,
    Literal(ComputedColor),
    Mix(color::Mix),
}

impl Ink {
    pub(super) fn parse(value: &str) -> Result<Self> {
        match value {
            "currentcolor" => Ok(Self::Current),
            _ if value.starts_with("color-mix(") => color::Mix::parse(value).map(Self::Mix),
            _ => Ok(Self::Literal(color::parse(value)?)),
        }
    }

    pub(super) fn resolve(self, current: ComputedColor) -> ComputedColor {
        match self {
            Self::Current => current,
            Self::Literal(c) => c,
            Self::Mix(mix) => mix.resolve(current),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Component {
    Width(Distance),
    Solid(bool),
    Color(Ink),
}

#[derive(Clone, Copy)]
pub(super) struct Specified {
    pub width: Distance,
    pub solid: bool,
    pub color: Ink,
}

impl Default for Specified {
    fn default() -> Self { Self { width: Distance::px(3.0), solid: false, color: Ink::Current } }
}

impl Specified {
    pub(super) fn compute(self, current: ComputedColor, viewport: Viewport) -> Border {
        let width = if self.solid { self.width.compute(viewport).max(0.) } else { 0.0 };
        Border { width, color: self.color.resolve(current).to_color() }
    }
}

const INVALID: Error = Unsupported("CSS border");

fn width(value: &str) -> Result<Distance> {
    match value {
        "thin" => Ok(Distance::px(1.0)),
        "medium" => Ok(Distance::px(3.0)),
        "thick" => Ok(Distance::px(5.0)),
        _ => match length(value, LengthKind::Size)? {
            SpecifiedLength::Length(distance) => Ok(distance),
            _ => Err(INVALID),
        },
    }
}

fn solid(value: &str) -> Result<bool> {
    match value {
        "solid" => Ok(true),
        "none" | "hidden" => Ok(false),
        _ => Err(Unsupported("CSS border style")),
    }
}

fn shorthand(value: &str) -> Result<Specified> {
    let mut size = None;
    let mut style = None;
    let mut color = None;
    for part in edge_values(value) {
        match part {
            "solid" | "none" | "hidden" if style.is_none() => style = Some(solid(part)?),
            "dotted" | "dashed" | "double" | "groove" | "ridge" | "inset" | "outset" => {
                return Err(Unsupported("CSS border style"));
            }
            _ if matches!(part, "thin" | "medium" | "thick") || part.starts_with("calc(")
                || part.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) => {
                if size.is_some() { return Err(INVALID); }
                size = Some(width(part)?);
            }
            _ if color.is_none() => color = Some(Ink::parse(part)?),
            _ => return Err(INVALID),
        }
    }
    if size.is_none() && style.is_none() && color.is_none() { return Err(INVALID); }
    Ok(Specified {
        width: size.unwrap_or(Specified::default().width),
        solid: style.unwrap_or(false),
        color: color.unwrap_or_default(),
    })
}

pub(super) fn expand(name: &str, value: &str, important: bool, out: &mut Buf<Declaration>) -> Result<()> {
    let suffix = name.strip_prefix("border-").unwrap_or("");
    let (first, rest) = suffix.split_once('-').unwrap_or((suffix, ""));
    let side = crate::side(first);
    let field = if side.is_some() { rest } else { suffix };
    let mut emit = |index, part| {
        if out.as_slice().len() >= 256 { return Err(Limit); }
        out.push(Declaration { property: Property::Border(index, part), important });
        Ok(())
    };
    if field.is_empty() {
        if name.ends_with('-') { return Err(INVALID); }
        let edge = shorthand(value)?;
        for i in 0..4 {
            if side.is_some_and(|s| s != i) { continue; }
            emit(i, Component::Width(edge.width))?;
            emit(i, Component::Solid(edge.solid))?;
            emit(i, Component::Color(edge.color))?;
        }
        return Ok(());
    }
    let component = |token: &str| match field {
        "width" => width(token).map(Component::Width),
        "style" => solid(token).map(Component::Solid),
        "color" => Ink::parse(token).map(Component::Color),
        _ => Err(INVALID),
    };
    if let Some(side) = side {
        return emit(side, component(value)?);
    }
    for (i, part) in crate::four_sides(value, component)?.into_iter().enumerate() {
        emit(i, part)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cascade, Element, Source, Style, declarations};

    const RED: Color = Color([255, 0, 0, 255]);
    const BLUE: Color = Color([0, 0, 255, 255]);

    fn resolve(sheet: &str, inline: &str, parent: Option<Color>) -> Result<Style> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        cascade.apply(declarations(sheet)?.as_slice(), Source::Sheet([1, 0, 0]));
        cascade.apply(declarations(inline)?.as_slice(), Source::Inline);
        Ok(cascade.compute(parent.map(ComputedColor::from)))
    }

    #[test]
    fn shorthands_reset_omitted_components_but_keep_stronger_longhands() -> Result<()> {
        let style = resolve(
            "border-left-width:7px!important;border-bottom-color:blue!important;border:thin red solid",
            "border:solid;border-right:5px red;border-top:rgb(255 0 0) solid 2px",
            None,
        )?;
        assert_eq!(style.border.map(|b| b.device_width(1)), [2., 0., 3., 7.]);
        assert_eq!(style.border.map(|b| b.color), [RED, RED, BLUE, Color([0, 0, 0, 255])]);
        Ok(())
    }

    #[test]
    fn edge_lists_and_width_snapping_respect_the_final_style() -> Result<()> {
        let style = resolve(
            "border-width:.5px 2.9px medium thick;border-color:red blue red",
            "border-style:solid hidden none;border-left-style:solid;border-right-style:solid",
            None,
        )?;
        assert_eq!(style.border.map(|b| b.device_width(1)), [1., 2., 0., 5.]);
        assert_eq!(style.border.map(|b| b.device_width(2)), [1., 5., 0., 10.]);
        assert_eq!(style.border.map(|b| b.color), [RED, BLUE, RED, BLUE]);
        let style = resolve("border:solid 1pt transparent", "border-width:calc(1px - 2px) thin", None)?;
        assert_eq!(style.border.map(|b| b.device_width(1)), [0., 1., 0., 1.]);
        assert_eq!(style.border[1].color, Color::default());
        Ok(())
    }

    #[test]
    fn mix_uses_inherited_color_for_foreground_then_local_color_for_background_and_edges() -> Result<()> {
        // CSS Color WPT color-mix-currentcolor-nested-for-color-property.html.
        let nested = "color-mix(in srgb, color-mix(in srgb, currentColor 50%, color(srgb 0 1 0)), white)";
        let style = resolve(
            &format!("color:{nested}!important; border:solid currentcolor"),
            "color:red; background:currentcolor", Some(BLUE),
        )?;
        assert_eq!(style.color, Color([128,191,191,255]));
        assert_eq!(style.background, style.color);
        assert_eq!(style.border.map(|b| b.color), [style.color; 4]);

        let style = resolve(
            "background:padding-box COLOR-MIX(in srgb, CurrentColor, lime 50%);\
             border:solid 2px color-mix(in srgb,currentColor,transparent)",
            "border-bottom-color:color-mix(in srgb,red 25%,currentColor); color:blue", Some(RED),
        )?;
        assert_eq!(style.color, BLUE);
        assert_eq!(style.background, Color([0,128,128,255]));
        assert_eq!(style.border[0].color, Color([0,0,255,128]));
        assert_eq!(style.border[2].color, Color([64,0,191,255]));
        assert_eq!(style.border[2].width, 2.);
        Ok(())
    }

    #[test]
    fn mix_premultiplies_the_final_current_color_in_every_position() -> Result<()> {
        let style = resolve(
            "border-color:color-mix(in srgb,currentColor,blue) color-mix(in srgb,transparent,currentColor);\
             background-color:color-mix(in srgb,currentColor 50%, currentColor 25%)",
            "color:color-mix(in srgb,currentColor,transparent)", Some(RED),
        )?;
        assert_eq!(style.color, Color([255,0,0,128]));
        assert_eq!(style.background, Color([255,0,0,96]));
        assert_eq!(style.border[1].color, Color([255,0,0,64]));
        assert_eq!(style.border[3].color, style.border[1].color);
        Ok(())
    }

    #[test]
    fn foreground_preserves_extended_channels_and_alpha_until_each_final_paint() -> Result<()> {
        for (source, expected) in [
            ("color(srgb 1 0 0 / .5)", [85, 0, 170, 191]),
            ("color-mix(in srgb,red,transparent)", [85, 0, 170, 191]),
            ("rgba(255,0,0,.5)", [85, 0, 170, 192]),
            ("color(srgb 1.5 0 -1)", [191, 0, 0, 255]),
            ("color(srgb 1 0 0 / 0)", [0, 0, 255, 128]),
        ] {
            let style = resolve(
                "background:color-mix(in srgb,currentColor,blue);border:solid color-mix(in srgb,blue,currentColor)",
                &format!("color:{source}"), None,
            )?;
            assert_eq!(style.background, Color(expected), "{source}");
            assert_eq!(style.border.map(|b| b.color), [Color(expected); 4], "{source}");
        }
        Ok(())
    }

    #[test]
    fn current_color_follows_the_final_inherited_or_local_foreground() -> Result<()> {
        let parent = resolve("color:red!important", "color:blue", None)?;
        let child = resolve("border:solid; background:currentColor", "color:currentColor", Some(parent.color))?;
        assert_eq!(child.border[0].color, RED);
        assert_eq!(child.background, RED);
        let local = resolve("border:solid currentcolor", "border-left-color:red;color:blue", Some(child.color))?;
        assert_eq!(local.border.map(|b| b.color), [BLUE, BLUE, BLUE, RED]);
        Ok(())
    }

    #[test]
    fn invalid_or_unsupported_edges_do_not_get_approximated() {
        for input in [
            "border:", "border:solid solid", "border:1px 2px", "border:red blue", "border:1% solid",
            "border-left-width:-1px", "border-width:calc(4px + 1%)", "border:double 5px",
            "border-top-style:dotted", "border-style:dashed", "border-color:red red red red red",
            "border-top-color:red blue", "border-top-:solid", "border-radius:3px", "border-width:auto",
        ] {
            assert!(matches!(declarations(input), Err(Unsupported(_))), "{input}");
        }
        assert!(declarations(&"border:solid;".repeat(21)).is_ok());
        assert!(matches!(declarations(&"border:solid;".repeat(22)), Err(Limit)));
    }
}
