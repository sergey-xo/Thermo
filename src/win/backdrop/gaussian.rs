// Windows.UI.Composition consumes a description of a D2D effect. Implement
// its small interop contract directly, without requiring the Win2D DLL.
use super::Trace;
use windows::{
    core::{implement, Interface, Result, GUID, HSTRING, PCWSTR},
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
    },
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER},
        Graphics::Direct2D::{CLSID_D2D1GaussianBlur, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED},
        System::WinRT::Graphics::Direct2D::{
            IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
            GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
        },
    },
    UI::Composition::{CompositionEffectBrush, CompositionEffectSourceParameter, Compositor},
};

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Gaussian {
    source: IGraphicsEffectSource,
    sigma: f32,
    name: std::sync::Mutex<HSTRING>,
}

impl IGraphicsEffectSource_Impl for Gaussian_Impl {}
impl IGraphicsEffect_Impl for Gaussian_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
    fn SetName(&self, value: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = value.clone();
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Gaussian_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if name.is_null() || index.is_null() || mapping.is_null() {
            return Err(E_POINTER.into());
        }
        // The property name and output pointers are supplied by the compositor.
        unsafe {
            *index = match name.to_string().map_err(|_| E_INVALIDARG)?.as_str() {
                "BlurAmount" | "StandardDeviation" => 0,
                "Optimization" => 1,
                "BorderMode" => 2,
                _ => return Err(E_INVALIDARG.into()),
            };
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.sigma)?,
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?,
            2 => PropertyValue::CreateUInt32(1)?, // D2D1_BORDER_MODE_HARD protects the edges.
            _ => return Err(E_INVALIDARG.into()),
        }
        .cast()
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index != 0 {
            return Err(E_INVALIDARG.into());
        }
        Ok(self.source.clone())
    }
}

pub(super) fn brush(c: &Compositor, sigma: f32) -> super::StageResult<CompositionEffectBrush> {
    let name = HSTRING::from("Backdrop");
    let source =
        CompositionEffectSourceParameter::Create(&name).stage("Create source parameter")?;
    let effect: IGraphicsEffect = Gaussian {
        source: source.cast().stage("IGraphicsEffectSource")?,
        sigma,
        name: std::sync::Mutex::new(HSTRING::from("Blur")),
    }
    .into();
    let factory = c
        .CreateEffectFactory(&effect)
        .stage("CreateEffectFactory(GaussianBlur)")?;
    if let Ok(status) = factory.LoadStatus() {
        use windows::UI::Composition::CompositionEffectFactoryLoadStatus as Status;
        if status != Status::Success && status != Status::Pending {
            let code = factory
                .ExtendedError()
                .map(|hr| hr.0 as u32)
                .unwrap_or_default();
            return Err(format!(
                "GaussianBlur factory status {} (0x{code:08X})",
                status.0
            ));
        }
    }
    let effect_brush = factory.CreateBrush().stage("CreateBrush(GaussianBlur)")?;
    let backdrop = c.CreateBackdropBrush().stage("CreateBackdropBrush")?;
    effect_brush
        .SetSourceParameter(&name, &backdrop)
        .stage("SetSourceParameter")?;
    Ok(effect_brush)
}

// Run on a Windows desktop with `cargo test --release windows_blur_graph -- --ignored`.
// This exercises the real WinRT factory and source binding without sensor hardware.
#[cfg(test)]
#[test]
#[ignore = "requires an interactive Windows desktop with composition"]
fn windows_blur_graph() -> super::StageResult<()> {
    use crate::model::Blur;
    let runtime = unsafe { super::Runtime::start()? };
    let compositor = runtime.compositor.as_ref().ok_or("no compositor")?;
    for level in [Blur::Soft, Blur::Medium, Blur::Strong] {
        let input = brush(compositor, level.sigma(50))?;
        let visual = compositor.CreateSpriteVisual().stage("test visual")?;
        visual.SetBrush(&input).stage("test brush")?;
        visual
            .Brush()
            .stage("read back brush")?
            .cast::<CompositionEffectBrush>()
            .stage("verify brush type")?;
    }
    Ok(())
}
