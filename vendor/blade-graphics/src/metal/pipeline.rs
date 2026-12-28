use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{self as metal, MTLDevice, MTLLibrary};

fn map_blend_factor(factor: crate::BlendFactor) -> metal::MTLBlendFactor {
    use crate::BlendFactor as Bf;
    use metal::MTLBlendFactor as Mbf;

    match factor {
        Bf::Zero => Mbf::Zero,
        Bf::One => Mbf::One,
        Bf::Src => Mbf::SourceColor,
        Bf::OneMinusSrc => Mbf::OneMinusSourceColor,
        Bf::Dst => Mbf::DestinationColor,
        Bf::OneMinusDst => Mbf::OneMinusDestinationColor,
        Bf::SrcAlpha => Mbf::SourceAlpha,
        Bf::OneMinusSrcAlpha => Mbf::OneMinusSourceAlpha,
        Bf::DstAlpha => Mbf::DestinationAlpha,
        Bf::OneMinusDstAlpha => Mbf::OneMinusDestinationAlpha,
        Bf::Constant => Mbf::BlendColor,
        Bf::OneMinusConstant => Mbf::OneMinusBlendColor,
        Bf::SrcAlphaSaturated => Mbf::SourceAlphaSaturated,
    }
}

fn map_blend_op(operation: crate::BlendOperation) -> metal::MTLBlendOperation {
    use crate::BlendOperation as Bo;
    use metal::MTLBlendOperation as Mbo;

    match operation {
        Bo::Add => Mbo::Add,
        Bo::Subtract => Mbo::Subtract,
        Bo::ReverseSubtract => Mbo::ReverseSubtract,
        Bo::Min => Mbo::Min,
        Bo::Max => Mbo::Max,
    }
}

fn map_blend_component(
    component: &crate::BlendComponent,
) -> (
    metal::MTLBlendOperation,
    metal::MTLBlendFactor,
    metal::MTLBlendFactor,
) {
    (
        map_blend_op(component.operation),
        map_blend_factor(component.src_factor),
        map_blend_factor(component.dst_factor),
    )
}

fn map_stencil_op(op: crate::StencilOperation) -> metal::MTLStencilOperation {
    use crate::StencilOperation as So;
    use metal::MTLStencilOperation as Mso;

    match op {
        So::Keep => Mso::Keep,
        So::Zero => Mso::Zero,
        So::Replace => Mso::Replace,
        So::IncrementClamp => Mso::IncrementClamp,
        So::IncrementWrap => Mso::IncrementWrap,
        So::DecrementClamp => Mso::DecrementClamp,
        So::DecrementWrap => Mso::DecrementWrap,
        So::Invert => Mso::Invert,
    }
}

fn create_stencil_desc(
    face: &crate::StencilFaceState,
    read_mask: u32,
    write_mask: u32,
) -> Retained<metal::MTLStencilDescriptor> {
    let desc = unsafe { metal::MTLStencilDescriptor::new() };
    desc.setStencilCompareFunction(super::map_compare_function(face.compare));
    desc.setReadMask(read_mask);
    desc.setWriteMask(write_mask);
    desc.setStencilFailureOperation(map_stencil_op(face.fail_op));
    desc.setDepthFailureOperation(map_stencil_op(face.depth_fail_op));
    desc.setDepthStencilPassOperation(map_stencil_op(face.pass_op));
    desc
}

fn create_depth_stencil_desc(
    state: &crate::DepthStencilState,
) -> Retained<metal::MTLDepthStencilDescriptor> {
    let desc = unsafe { metal::MTLDepthStencilDescriptor::new() };
    desc.setDepthCompareFunction(super::map_compare_function(state.depth_compare));
    desc.setDepthWriteEnabled(state.depth_write_enabled);

    let s = &state.stencil;
    if s.front != crate::StencilFaceState::IGNORE {
        let face_desc = create_stencil_desc(&s.front, s.read_mask, s.write_mask);
        desc.setFrontFaceStencil(Some(&face_desc));
    }
    if s.back != crate::StencilFaceState::IGNORE {
        let face_desc = create_stencil_desc(&s.back, s.read_mask, s.write_mask);
        desc.setBackFaceStencil(Some(&face_desc));
    }

    desc
}

type Function = Retained<ProtocolObject<dyn metal::MTLFunction>>;

/// The groups' slots, none used yet.
fn make_layout(groups: &[&crate::ShaderDataLayout]) -> super::PipelineLayout {
    groups
        .iter()
        .map(|group| {
            let none = || vec![None; group.bindings.len()].into_boxed_slice();
            super::GroupSlots {
                vertex: none(),
                fragment: none(),
                compute: none(),
            }
        })
        .collect()
}

impl super::Context {
    /// The library with every function of `shader`, compiled the first time
    /// it's asked for.
    fn library(&self, shader: &crate::Shader) -> super::Library {
        let key = shader as *const crate::Shader as usize;
        let mut libraries = self.libraries.lock().unwrap();
        if let Some((_, library)) = libraries.iter().find(|(of, _)| *of == key) {
            return library.clone();
        }
        let options = metal::MTLCompileOptions::new();
        options.setLanguageVersion(self.info.language_version);
        options.setPreserveInvariance(true);
        let library = self
            .device
            .lock()
            .unwrap()
            .newLibraryWithSource_options_error(&NSString::from_str(shader.code), Some(&options))
            .unwrap_or_else(|err| {
                panic!("MSL compilation error:\n{}", err.localizedDescription());
            });
        libraries.push((key, library.clone()));
        library
    }

    /// An entry point's function. Where its resources are is noted in
    /// `layout`, by their names in `groups`.
    fn load_function(
        &self,
        sf: crate::ShaderFunction,
        groups: &[&crate::ShaderDataLayout],
        layout: &mut super::PipelineLayout,
    ) -> Function {
        let entry = sf.entry();
        for global in entry.globals {
            let (group, binding) = groups
                .iter()
                .enumerate()
                .find_map(|(at, group)| {
                    let mut bindings = group.bindings.iter();
                    let binding = bindings.position(|(name, _)| *name == global.name)?;
                    Some((at, binding))
                })
                .unwrap_or_else(|| {
                    panic!(
                        "Unable to resolve binding for '{}' in '{}'",
                        global.name, entry.name
                    )
                });
            assert_eq!(
                groups[group].bindings[binding].1, global.binding,
                "Mismatched type for binding '{}'",
                global.name
            );
            let slots = &mut layout[group];
            let slots = match entry.stage {
                crate::ShaderStage::Vertex => &mut slots.vertex,
                crate::ShaderStage::Fragment => &mut slots.fragment,
                crate::ShaderStage::Compute => &mut slots.compute,
            };
            slots[binding] = Some(global.slot);
        }
        self.library(sf.shader)
            .newFunctionWithName(&NSString::from_str(entry.function))
            .expect("the shaders have every function they list")
    }
}

impl super::Context {
    pub fn create_compute_pipeline(&self, desc: crate::ComputePipelineDesc) -> super::ComputePipeline {
        let mut layout = make_layout(desc.data_layouts);
        objc2::rc::autoreleasepool(|_| {
            let function = self.load_function(desc.compute, desc.data_layouts, &mut layout);
            let raw = self
                .device
                .lock()
                .unwrap()
                .newComputePipelineStateWithFunction_error(&function)
                .unwrap();
            let [width, height, depth] = desc.compute.entry().workgroup_size;
            super::ComputePipeline {
                raw,
                layout,
                wg_size: metal::MTLSize {
                    width: width as _,
                    height: height as _,
                    depth: depth as _,
                },
            }
        })
    }

    pub fn destroy_compute_pipeline(&self, _pipeline: &mut super::ComputePipeline) {
        //TODO: is there a way to release?
    }

    pub fn create_render_pipeline(&self, desc: crate::RenderPipelineDesc) -> super::RenderPipeline {
        let mut layout = make_layout(desc.data_layouts);
        // Skaera's shaders read their vertices from storage buffers.
        assert!(desc.vertex_fetches.is_empty(), "vertex buffers aren't bound here");

        let triangle_fill_mode = match desc.primitive.wireframe {
            false => metal::MTLTriangleFillMode::Fill,
            true => metal::MTLTriangleFillMode::Lines,
        };

        let (primitive_class, primitive_type) = match desc.primitive.topology {
            crate::PrimitiveTopology::PointList => (
                metal::MTLPrimitiveTopologyClass::Point,
                metal::MTLPrimitiveType::Point,
            ),
            crate::PrimitiveTopology::LineList => (
                metal::MTLPrimitiveTopologyClass::Line,
                metal::MTLPrimitiveType::Line,
            ),
            crate::PrimitiveTopology::LineStrip => (
                metal::MTLPrimitiveTopologyClass::Line,
                metal::MTLPrimitiveType::LineStrip,
            ),
            crate::PrimitiveTopology::TriangleList => (
                metal::MTLPrimitiveTopologyClass::Triangle,
                metal::MTLPrimitiveType::Triangle,
            ),
            crate::PrimitiveTopology::TriangleStrip => (
                metal::MTLPrimitiveTopologyClass::Triangle,
                metal::MTLPrimitiveType::TriangleStrip,
            ),
        };

        objc2::rc::autoreleasepool(|_| {
            let descriptor = metal::MTLRenderPipelineDescriptor::new();

            let vertex = self.load_function(desc.vertex, desc.data_layouts, &mut layout);
            descriptor.setVertexFunction(Some(&vertex));
            descriptor.setRasterSampleCount(desc.multisample_state.sample_count as _);
            descriptor.setAlphaToCoverageEnabled(desc.multisample_state.alpha_to_coverage);
            if let Some(fragment) = desc.fragment {
                let fragment = self.load_function(fragment, desc.data_layouts, &mut layout);
                descriptor.setFragmentFunction(Some(&fragment));
            }

            for (i, ct) in desc.color_targets.iter().enumerate() {
                let at_descriptor =
                    unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(i) };
                at_descriptor.setPixelFormat(super::map_texture_format(ct.format));

                let mut write_mask = metal::MTLColorWriteMask::empty();
                if ct.write_mask.contains(crate::ColorWrites::RED) {
                    write_mask |= metal::MTLColorWriteMask::Red;
                }
                if ct.write_mask.contains(crate::ColorWrites::GREEN) {
                    write_mask |= metal::MTLColorWriteMask::Green;
                }
                if ct.write_mask.contains(crate::ColorWrites::BLUE) {
                    write_mask |= metal::MTLColorWriteMask::Blue;
                }
                if ct.write_mask.contains(crate::ColorWrites::ALPHA) {
                    write_mask |= metal::MTLColorWriteMask::Alpha;
                }
                at_descriptor.setWriteMask(write_mask);

                if let Some(ref blend) = ct.blend {
                    at_descriptor.setBlendingEnabled(true);
                    let (color_op, color_src, color_dst) = map_blend_component(&blend.color);
                    let (alpha_op, alpha_src, alpha_dst) = map_blend_component(&blend.alpha);

                    at_descriptor.setRgbBlendOperation(color_op);
                    at_descriptor.setSourceRGBBlendFactor(color_src);
                    at_descriptor.setDestinationRGBBlendFactor(color_dst);

                    at_descriptor.setAlphaBlendOperation(alpha_op);
                    at_descriptor.setSourceAlphaBlendFactor(alpha_src);
                    at_descriptor.setDestinationAlphaBlendFactor(alpha_dst);
                }
            }

            let depth_stencil = match desc.depth_stencil {
                Some(ref ds) => {
                    let raw_format = super::map_texture_format(ds.format);
                    descriptor.setDepthAttachmentPixelFormat(raw_format);
                    if ds.format.aspects().contains(crate::TexelAspects::STENCIL) {
                        descriptor.setStencilAttachmentPixelFormat(raw_format);
                    }

                    let ds_descriptor = create_depth_stencil_desc(ds);
                    let raw = self
                        .device
                        .lock()
                        .unwrap()
                        .newDepthStencilStateWithDescriptor(&ds_descriptor)
                        .unwrap();
                    Some((raw, ds.bias))
                }
                None => None,
            };

            if !desc.name.is_empty() {
                descriptor.setLabel(Some(&NSString::from_str(desc.name)));
            }

            let raw = self
                .device
                .lock()
                .unwrap()
                .newRenderPipelineStateWithDescriptor_error(&descriptor)
                .unwrap();

            super::RenderPipeline {
                raw,
                layout,
                primitive_type,
                triangle_fill_mode,
                front_winding: match desc.primitive.front_face {
                    crate::FrontFace::Cw => metal::MTLWinding::Clockwise,
                    crate::FrontFace::Ccw => metal::MTLWinding::CounterClockwise,
                },
                cull_mode: match desc.primitive.cull_mode {
                    None => metal::MTLCullMode::None,
                    Some(crate::Face::Front) => metal::MTLCullMode::Front,
                    Some(crate::Face::Back) => metal::MTLCullMode::Back,
                },
                depth_clip_mode: if desc.primitive.unclipped_depth {
                    metal::MTLDepthClipMode::Clamp
                } else {
                    metal::MTLDepthClipMode::Clip
                },
                depth_stencil,
            }
        })
    }

    pub fn destroy_render_pipeline(&self, _pipeline: &mut super::RenderPipeline) {
        //TODO: is there a way to release?
    }
}
