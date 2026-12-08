//! Программный Direct2D + DirectWrite (`D2D1_RENDER_TARGET_TYPE_SOFTWARE`) без загрузки GPU-драйверов.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{w, BOOL, HSTRING};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    IDWriteTextLayout, IDWriteTypography, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_GDI_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};
use windows_numerics::Vector2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
}

impl Weight {
    fn into_dw(self) -> DWRITE_FONT_WEIGHT {
        match self {
            Self::Regular => DWRITE_FONT_WEIGHT_REGULAR,
            Self::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            Self::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FormatKey {
    family: String,
    size_tenths: u16,
    weight: Weight,
    align: TextAlign,
}

pub struct D2DContext {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    display_family: &'static str,
    ui_family: &'static str,
    round_stroke: Option<ID2D1StrokeStyle>,
    tabular_typo: Option<IDWriteTypography>,
    format_cache: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
}

/// Выбирает первое доступное в системе семейство шрифтов DirectWrite (включая пользовательские).
fn resolve_font_family(dwrite: &IDWriteFactory, candidates: &[&'static str]) -> &'static str {
    let mut collection: Option<IDWriteFontCollection> = None;
    if unsafe { dwrite.GetSystemFontCollection(&mut collection, false) }.is_ok() {
        if let Some(col) = collection {
            for &name in candidates {
                let wide = HSTRING::from(name);
                let mut index = 0u32;
                let mut exists = BOOL(0);
                if unsafe { col.FindFamilyName(&wide, &mut index, &mut exists) }.is_ok()
                    && exists.as_bool()
                {
                    return name;
                }
            }
        }
    }
    candidates.last().copied().unwrap_or("Segoe UI")
}

impl D2DContext {
    pub fn new() -> windows::core::Result<Self> {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }?;
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        let display_family =
            resolve_font_family(&dwrite, &["Onest", "Segoe UI Variable Display", "Segoe UI"]);
        let ui_family =
            resolve_font_family(&dwrite, &["Onest", "Segoe UI Variable Text", "Segoe UI"]);
        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        let round_stroke = unsafe { factory.CreateStrokeStyle(&stroke_props, None) }.ok();
        let tabular_typo = unsafe { dwrite.CreateTypography() }.ok().and_then(|typo| {
            let feat = DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            };
            unsafe { typo.AddFontFeature(feat) }.ok().map(|()| typo)
        });

        Ok(Self {
            factory,
            dwrite,
            display_family,
            ui_family,
            round_stroke,
            tabular_typo,
            format_cache: RefCell::new(HashMap::new()),
        })
    }

    pub fn display_font(&self) -> &'static str {
        self.display_family
    }

    pub fn ui_font(&self) -> &'static str {
        self.ui_family
    }

    pub fn text_format(
        &self,
        family: &str,
        px_size: f32,
        weight: Weight,
        align: TextAlign,
    ) -> windows::core::Result<IDWriteTextFormat> {
        let clamped = px_size.max(8.0);
        let key = FormatKey {
            family: family.to_string(),
            size_tenths: (clamped * 10.0).round() as u16,
            weight,
            align,
        };
        if let Some(cached) = self.format_cache.borrow().get(&key) {
            return Ok(cached.clone());
        }

        let fam = HSTRING::from(family);
        let fmt = unsafe {
            self.dwrite.CreateTextFormat(
                &fam,
                None,
                weight.into_dw(),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                clamped,
                w!("ru-RU"),
            )
        }?;
        let d_align = match align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe {
            let _ = fmt.SetTextAlignment(d_align);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if let Ok(ellipsis) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trim, &ellipsis);
            }
        }
        self.format_cache.borrow_mut().insert(key, fmt.clone());
        Ok(fmt)
    }

    fn create_layout_tnum(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout: IDWriteTextLayout = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
        }
        .ok()?;
        if let Some(ref typo) = self.tabular_typo {
            let range = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: wide.len() as u32,
            };
            unsafe {
                let _ = layout.SetTypography(typo, range);
            }
        }
        Some(layout)
    }

    /// Измеряет ширину и высоту строки с табличными цифрами (`tnum`) в пикселях.
    pub fn measure_text_tabular(&self, text: &str, fmt: &IDWriteTextFormat) -> (f32, f32) {
        let Some(layout) = self.create_layout_tnum(text, fmt, 4096.0, 1024.0) else {
            return (0.0, 0.0);
        };
        let mut metrics = Default::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            (metrics.widthIncludingTrailingWhitespace, metrics.height)
        } else {
            (0.0, 0.0)
        }
    }

    fn create_dc_target(
        &self,
        props: &D2D1_RENDER_TARGET_PROPERTIES,
    ) -> windows::core::Result<ID2D1DCRenderTarget> {
        unsafe { self.factory.CreateDCRenderTarget(props) }
    }
}

pub struct Surface {
    pub hdc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round_stroke: Option<ID2D1StrokeStyle>,
}

impl Surface {
    pub fn new_opaque(ctx: &D2DContext, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_mode(ctx, width, height, D2D1_ALPHA_MODE_IGNORE, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE)
    }

    pub fn new_transparent(ctx: &D2DContext, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_mode(ctx, width, height, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE)
    }

    fn new_mode(
        ctx: &D2DContext,
        width: i32,
        height: i32,
        alpha_mode: D2D1_ALPHA_MODE,
        text_aa: D2D1_TEXT_ANTIALIAS_MODE,
    ) -> windows::core::Result<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let hdc = unsafe { CreateCompatibleDC(None) };
        if hdc.0.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        struct DcCleanup(HDC, Option<(HGDIOBJ, HBITMAP)>);
        impl DcCleanup {
            fn new(hdc: HDC) -> Self {
                Self(hdc, None)
            }
            fn attach_bitmap(&mut self, old: HGDIOBJ, bmp: HBITMAP) {
                self.1 = Some((old, bmp));
            }
            fn disarm(self) {
                std::mem::forget(self);
            }
        }
        impl Drop for DcCleanup {
            fn drop(&mut self) {
                unsafe {
                    if let Some((old, bmp)) = self.1 {
                        let _ = SelectObject(self.0, old);
                        let _ = DeleteObject(bmp.into());
                    }
                    let _ = DeleteDC(self.0);
                }
            }
        }
        let mut cleanup = DcCleanup::new(hdc);

        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut c_void = std::ptr::null_mut();
        let bitmap = unsafe { CreateDIBSection(Some(hdc), &bi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) }?;
        let old_obj = unsafe { SelectObject(hdc, bitmap.into()) };
        cleanup.attach_bitmap(old_obj, bitmap);
        unsafe {
            std::ptr::write_bytes(bits_ptr.cast::<u8>(), 0, (w as usize) * (h as usize) * 4);
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: alpha_mode,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = ctx.create_dc_target(&props)?;
        let rc = RECT { left: 0, top: 0, right: w, bottom: h };
        unsafe {
            rt.BindDC(hdc, &rc)?;
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(text_aa);
        }
        let init_color = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
        let brush = unsafe { rt.CreateSolidColorBrush(&init_color, None) }?;
        cleanup.disarm();
        Ok(Self {
            hdc,
            bitmap,
            old_obj,
            rt,
            brush,
            round_stroke: ctx.round_stroke.clone(),
        })
    }

    pub fn begin(&self, clear: D2D1_COLOR_F) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&clear));
        }
    }

    pub fn end(&self) {
        unsafe {
            let _ = self.rt.EndDraw(None, None);
            let _ = GdiFlush();
        }
    }

    fn set_brush(&self, color: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color);
        }
        &self.brush
    }

    pub fn fill_rounded_rect(&self, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        let br = self.set_brush(color);
        let rr = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, br) };
    }

    pub fn stroke_rounded_rect(&self, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, width: f32) {
        let br = self.set_brush(color);
        let rr = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, br, width, None) };
    }

    pub fn fill_rect(&self, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        let br = self.set_brush(color);
        unsafe { self.rt.FillRectangle(&rect, br) };
    }

    pub fn draw_line(&self, p0: Vector2, p1: Vector2, color: D2D1_COLOR_F, width: f32) {
        let br = self.set_brush(color);
        unsafe { self.rt.DrawLine(p0, p1, br, width, self.round_stroke.as_ref()) };
    }

    pub fn fill_ellipse(&self, center: Vector2, rx: f32, ry: f32, color: D2D1_COLOR_F) {
        let br = self.set_brush(color);
        let ell = D2D1_ELLIPSE { point: center, radiusX: rx, radiusY: ry };
        unsafe { self.rt.FillEllipse(&ell, br) };
    }

    pub fn draw_text(&self, text: &str, fmt: &IDWriteTextFormat, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        let br = self.set_brush(color);
        let snapped = D2D_RECT_F {
            left: rect.left.round(),
            top: rect.top.round(),
            right: rect.right.round(),
            bottom: rect.bottom.round(),
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(
                &wide,
                fmt,
                &snapped,
                br,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_GDI_NATURAL,
            );
        }
    }

    pub fn draw_text_tabular(
        &self,
        ctx: &D2DContext,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        let Some(layout) = ctx.create_layout_tnum(text, fmt, rect.right - rect.left, rect.bottom - rect.top) else {
            self.draw_text(text, fmt, rect, color);
            return;
        };
        let br = self.set_brush(color);
        let origin = Vector2 { X: rect.left.round(), Y: rect.top.round() };
        unsafe { self.rt.DrawTextLayout(origin, &layout, br, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
    }

    /// Рисует чистую монохромную векторную иконку встречных стрелок раскладки (`⇄`) в границах `rect`.
    /// При `paused = true` добавляет тонкое диагональное перечёркивание в том же векторном стиле.
    pub fn draw_switch_icon(
        &self,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
        stroke_w: f32,
        paused: bool,
    ) {
        let w = (rect.right - rect.left).max(1.0);
        let h = (rect.bottom - rect.top).max(1.0);
        let lx = |u: f32| rect.left + w * u;
        let ly = |v: f32| rect.top + h * v;

        // Верхняя стрелка вправо
        self.draw_line(
            Vector2 { X: lx(0.14), Y: ly(0.32) },
            Vector2 { X: lx(0.84), Y: ly(0.32) },
            color,
            stroke_w,
        );
        self.draw_line(
            Vector2 { X: lx(0.64), Y: ly(0.14) },
            Vector2 { X: lx(0.86), Y: ly(0.32) },
            color,
            stroke_w,
        );
        self.draw_line(
            Vector2 { X: lx(0.64), Y: ly(0.50) },
            Vector2 { X: lx(0.86), Y: ly(0.32) },
            color,
            stroke_w,
        );

        // Нижняя стрелка влево
        self.draw_line(
            Vector2 { X: lx(0.16), Y: ly(0.68) },
            Vector2 { X: lx(0.86), Y: ly(0.68) },
            color,
            stroke_w,
        );
        self.draw_line(
            Vector2 { X: lx(0.36), Y: ly(0.50) },
            Vector2 { X: lx(0.14), Y: ly(0.68) },
            color,
            stroke_w,
        );
        self.draw_line(
            Vector2 { X: lx(0.36), Y: ly(0.86) },
            Vector2 { X: lx(0.14), Y: ly(0.68) },
            color,
            stroke_w,
        );

        if paused {
            self.draw_line(
                Vector2 { X: lx(0.18), Y: ly(0.88) },
                Vector2 { X: lx(0.82), Y: ly(0.12) },
                color,
                stroke_w,
            );
        }
    }

    pub fn to_icon(&self) -> Option<HICON> {
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: self.bitmap,
            hbmColor: self.bitmap,
        };
        unsafe { CreateIconIndirect(&info) }.ok()
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.hdc, self.old_obj);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.hdc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{D2DContext, TextAlign, Weight};

    #[test]
    fn resolves_installed_font_and_measures_tabular_digits() {
        let ctx = D2DContext::new().expect("D2DContext::new");
        let ui = ctx.ui_font();
        let disp = ctx.display_font();
        assert!(matches!(ui, "Onest" | "Segoe UI Variable Text" | "Segoe UI"));
        assert!(matches!(
            disp,
            "Onest" | "Segoe UI Variable Display" | "Segoe UI"
        ));

        let fmt = ctx
            .text_format(ui, 12.5, Weight::Medium, TextAlign::Left)
            .expect("text_format");
        let (w1, h1) = ctx.measure_text_tabular("11 замен", &fmt);
        let (w8, h8) = ctx.measure_text_tabular("88 замен", &fmt);
        assert!(w1 > 0.0 && h1 > 0.0 && h8 > 0.0);
        assert!((w1 - w8).abs() < 0.75, "tnum width mismatch: {w1} vs {w8}");
    }
}
