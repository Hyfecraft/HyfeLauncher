//! El mismo dibujo que hace r3d por software, pero en la tarjeta grafica (Direct3D 11, sirve cualquier integrada).
//! Se pinta aparte al doble de tamaño, se reduce y se lee: gpui solo acepta imagenes.
use super::{Lienzo, Textura, Tri, SS};
use std::{collections::HashMap, sync::{Arc, Weak}};
use windows::{core::{s, Interface, Result, PCSTR}, Win32::{Foundation::HMODULE, Graphics::{Direct3D::{Fxc::D3DCompile, *}, Direct3D11::*, Dxgi::Common::*}}};

const HLSL: &str = r#"
Texture2D t : register(t0); SamplerState s : register(s0);
struct V { float4 p : SV_Position; float2 uv : UV; float4 c : COL; float n : NIV; };
V vs(float4 p : POS, float2 uv : UV, float4 c : COL, float n : NIV) { V o; o.p = p; o.uv = uv; o.c = c; o.n = n; return o; }
float4 opaco(V i) : SV_Target { float4 q = t.SampleLevel(s, i.uv, i.n); clip(q.a * i.c.a - 0.97); return float4(saturate(q.rgb * i.c.rgb), 1); }
float4 mezcla(V i) : SV_Target { float4 q = t.SampleLevel(s, i.uv, i.n); float a = q.a * i.c.a; if (a <= 0.01 || a >= 0.97) discard; return float4(saturate(q.rgb * i.c.rgb) * a, a); }
float4 todo(uint i : SV_VertexID) : SV_Position { return float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0.5, 1); }
float4 mitad(float4 p : SV_Position) : SV_Target { int3 q = int3(int2(p.xy) * 2, 0); return (t.Load(q) + t.Load(q + int3(1, 0, 0)) + t.Load(q + int3(0, 1, 0)) + t.Load(q + int3(1, 1, 0))) / 4; }
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct Vtx { p: [f32; 4], uv: [f32; 2], c: [f32; 4], n: f32 }

struct Destino { w: u32, h: u32, color: ID3D11RenderTargetView, leer: ID3D11ShaderResourceView, fondo: ID3D11DepthStencilView, sal: ID3D11Texture2D, sal_v: ID3D11RenderTargetView, copia: ID3D11Texture2D }
pub struct Gpu {
    dev: ID3D11Device, cx: ID3D11DeviceContext,
    vs: ID3D11VertexShader, opaco: ID3D11PixelShader, mezcla: ID3D11PixelShader, todo: ID3D11VertexShader, mitad: ID3D11PixelShader,
    forma: ID3D11InputLayout, punto: ID3D11SamplerState, suave: ID3D11SamplerState, sin_caras: ID3D11RasterizerState,
    z_escribe: ID3D11DepthStencilState, z_lee: ID3D11DepthStencilState, encima: ID3D11BlendState, blanco: ID3D11ShaderResourceView,
    verts: Option<(ID3D11Buffer, usize)>, destino: Option<Destino>, texturas: HashMap<usize, (Weak<Textura>, ID3D11ShaderResourceView)>,
}

fn compilar(f: PCSTR, perfil: PCSTR) -> Result<Vec<u8>> {
    let mut b = None;
    unsafe {
        D3DCompile(HLSL.as_ptr() as _, HLSL.len(), None, None, None, f, perfil, 0, 0, &mut b, None)?;
        let b = b.unwrap();
        Ok(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec())
    }
}

impl Gpu {
    pub fn nueva() -> Result<Self> {
        unsafe {
            let (mut dev, mut cx) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_SINGLETHREADED, Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut cx))?;
            let (dev, cx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), cx.unwrap());
            let bvs = compilar(s!("vs"), s!("vs_4_0"))?;
            let (mut vs, mut todo, mut opaco, mut mezcla, mut mitad) = (None, None, None, None, None);
            dev.CreateVertexShader(&bvs, None, Some(&mut vs))?;
            dev.CreateVertexShader(&compilar(s!("todo"), s!("vs_4_0"))?, None, Some(&mut todo))?;
            dev.CreatePixelShader(&compilar(s!("opaco"), s!("ps_4_0"))?, None, Some(&mut opaco))?;
            dev.CreatePixelShader(&compilar(s!("mezcla"), s!("ps_4_0"))?, None, Some(&mut mezcla))?;
            dev.CreatePixelShader(&compilar(s!("mitad"), s!("ps_4_0"))?, None, Some(&mut mitad))?;
            let el = |n: PCSTR, f: DXGI_FORMAT, o: u32| D3D11_INPUT_ELEMENT_DESC { SemanticName: n, Format: f, AlignedByteOffset: o, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, ..Default::default() };
            let mut forma = None;
            dev.CreateInputLayout(&[el(s!("POS"), DXGI_FORMAT_R32G32B32A32_FLOAT, 0), el(s!("UV"), DXGI_FORMAT_R32G32_FLOAT, 16), el(s!("COL"), DXGI_FORMAT_R32G32B32A32_FLOAT, 24), el(s!("NIV"), DXGI_FORMAT_R32_FLOAT, 40)], &bvs, Some(&mut forma))?;
            let filtro = |f| { let mut o = None; dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: f, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, ComparisonFunc: D3D11_COMPARISON_NEVER, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut o)).map(|_| o.unwrap()) };
            let mut sin_caras = None;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ..Default::default() }, Some(&mut sin_caras))?;
            let z = |w| { let mut o = None; dev.CreateDepthStencilState(&D3D11_DEPTH_STENCIL_DESC { DepthEnable: true.into(), DepthWriteMask: w, DepthFunc: D3D11_COMPARISON_GREATER_EQUAL, ..Default::default() }, Some(&mut o)).map(|_| o.unwrap()) };
            let mut bl = D3D11_BLEND_DESC::default();
            bl.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: true.into(), SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8 };
            let mut encima = None;
            dev.CreateBlendState(&bl, Some(&mut encima))?;
            let blanco = subir(&dev, &[(1, 1, vec![[255; 4]])])?;
            Ok(Self {
                punto: filtro(D3D11_FILTER_MIN_MAG_MIP_POINT)?, suave: filtro(D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT)?, z_escribe: z(D3D11_DEPTH_WRITE_MASK_ALL)?, z_lee: z(D3D11_DEPTH_WRITE_MASK_ZERO)?,
                vs: vs.unwrap(), opaco: opaco.unwrap(), mezcla: mezcla.unwrap(), todo: todo.unwrap(), mitad: mitad.unwrap(), forma: forma.unwrap(), sin_caras: sin_caras.unwrap(), encima: encima.unwrap(), blanco,
                dev, cx, verts: None, destino: None, texturas: HashMap::new(),
            })
        }
    }

    fn textura(&mut self, t: &Option<Arc<Textura>>) -> Result<ID3D11ShaderResourceView> {
        let Some(t) = t else { return Ok(self.blanco.clone()) };
        let k = Arc::as_ptr(t) as usize;
        if let Some((w, v)) = self.texturas.get(&k) { if w.strong_count() > 0 { return Ok(v.clone()); } }
        let v = subir(&self.dev, &t.niveles)?;
        self.texturas.insert(k, (Arc::downgrade(t), v.clone()));
        Ok(v)
    }

    fn preparar(&mut self, w: u32, h: u32) -> Result<()> {
        if self.destino.as_ref().is_some_and(|d| d.w >= w && d.h >= h) { return Ok(()); }
        let (w, h) = self.destino.take().map_or((w, h), |d| (w.max(d.w), h.max(d.h)));
        let tex = |w: u32, h: u32, f: DXGI_FORMAT, usa: u32, leer: bool| { let mut o = None; unsafe { self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: f, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: if leer { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT }, BindFlags: usa, CPUAccessFlags: if leer { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 }, MiscFlags: 0 }, None, Some(&mut o)) }.map(|_| o.unwrap()) };
        unsafe {
            let (rt, sr, ds) = (D3D11_BIND_RENDER_TARGET.0 as u32, D3D11_BIND_SHADER_RESOURCE.0 as u32, D3D11_BIND_DEPTH_STENCIL.0 as u32);
            let c = tex(w, h, DXGI_FORMAT_R8G8B8A8_UNORM, rt | sr, false)?;
            let z = tex(w, h, DXGI_FORMAT_D32_FLOAT, ds, false)?;
            let sal = tex(w / 2, h / 2, DXGI_FORMAT_R8G8B8A8_UNORM, rt, false)?;
            let copia = tex(w / 2, h / 2, DXGI_FORMAT_R8G8B8A8_UNORM, 0, true)?;
            let (mut color, mut leer, mut fondo, mut sal_v) = (None, None, None, None);
            self.dev.CreateRenderTargetView(&c, None, Some(&mut color))?;
            self.dev.CreateShaderResourceView(&c, None, Some(&mut leer))?;
            self.dev.CreateDepthStencilView(&z, None, Some(&mut fondo))?;
            self.dev.CreateRenderTargetView(&sal, None, Some(&mut sal_v))?;
            self.destino = Some(Destino { w, h, color: color.unwrap(), leer: leer.unwrap(), fondo: fondo.unwrap(), sal, sal_v: sal_v.unwrap(), copia });
        }
        Ok(())
    }

    pub fn pintar(&mut self, l: &Lienzo) -> Result<(usize, usize, Vec<[u8; 4]>)> {
        let (w, h) = (l.w, l.h);
        let (ow, oh) = (w / SS, h / SS);
        self.texturas.retain(|_, (w, _)| w.strong_count() > 0);
        self.preparar(w as u32, h as u32)?;
        // Lo opaco agrupado por textura; lo translucido, de lejos a cerca
        let id = |t: &Tri| t.tex.as_ref().map_or(0, |t| Arc::as_ptr(t) as usize);
        let mut orden: Vec<&Tri> = l.tris.iter().collect();
        orden.sort_by_key(|t| id(t));
        let n = orden.len();
        orden.extend(l.translucidos().into_iter().map(|i| &l.tris[i]));
        if n == 0 { return Ok((ow, oh, vec![[0; 4]; ow * oh])); }
        let v: Vec<Vtx> = orden.iter().flat_map(|t| std::array::from_fn::<_, 3, _>(|i| {
            let [x, y, iz] = t.v[i];
            let q = 1. / iz; // la profundidad queda en 1/z, como en el dibujo por software
            Vtx { p: [(x / w as f32 * 2. - 1.) * q, (1. - y / h as f32 * 2.) * q, 1., q], uv: t.uv[i], c: t.c[i], n: t.niv as f32 }
        })).collect();
        // Tramos seguidos con la misma textura
        let mut tramos: Vec<(usize, usize, ID3D11ShaderResourceView, bool)> = vec![];
        let mut antes = usize::MAX;
        for (i, t) in orden.iter().enumerate() {
            if i != n && antes == id(t) { tramos.last_mut().unwrap().1 += 1; continue; }
            antes = id(t);
            tramos.push((i, 1, self.textura(&t.tex)?, t.tex.as_ref().is_some_and(|t| t.suave)));
        }
        unsafe {
            if self.verts.as_ref().is_none_or(|b| b.1 < v.len()) {
                let cabe = (v.len() * 3 / 2).max(12000);
                let mut b = None;
                self.dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: (cabe * size_of::<Vtx>()) as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() }, None, Some(&mut b))?;
                self.verts = Some((b.unwrap(), cabe));
            }
            let (cx, d, vb) = (&self.cx, self.destino.as_ref().unwrap(), &self.verts.as_ref().unwrap().0);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            cx.Map(vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
            std::ptr::copy_nonoverlapping(v.as_ptr(), m.pData as *mut Vtx, v.len());
            cx.Unmap(vb, 0);
            let vista = |w: usize, h: usize| cx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() }]));
            cx.PSSetShaderResources(0, Some(&[None]));
            cx.ClearRenderTargetView(&d.color, &[0.; 4]);
            cx.ClearDepthStencilView(&d.fondo, D3D11_CLEAR_DEPTH.0 as u32, 0., 0);
            cx.OMSetRenderTargets(Some(&[Some(d.color.clone())]), &d.fondo);
            vista(w, h);
            cx.RSSetState(&self.sin_caras);
            cx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cx.IASetInputLayout(&self.forma);
            cx.IASetVertexBuffers(0, 1, Some(&Some(vb.clone())), Some(&(size_of::<Vtx>() as u32)), Some(&0));
            cx.VSSetShader(&self.vs, None);
            for (i, (de, cuantos, tex, suave)) in tramos.iter().enumerate() {
                if i == 0 { cx.PSSetShader(&self.opaco, None); cx.OMSetDepthStencilState(&self.z_escribe, 0); cx.OMSetBlendState(None, None, u32::MAX); }
                if *de == n { cx.PSSetShader(&self.mezcla, None); cx.OMSetDepthStencilState(&self.z_lee, 0); cx.OMSetBlendState(&self.encima, None, u32::MAX); }
                cx.PSSetShaderResources(0, Some(&[Some(tex.clone())]));
                cx.PSSetSamplers(0, Some(&[Some(if *suave { &self.suave } else { &self.punto }.clone())]));
                cx.Draw(*cuantos as u32 * 3, *de as u32 * 3);
            }
            // Reducir a la mitad y traerlo a memoria
            cx.OMSetRenderTargets(Some(&[Some(d.sal_v.clone())]), None);
            cx.OMSetBlendState(None, None, u32::MAX);
            vista(ow, oh);
            cx.IASetInputLayout(None);
            cx.VSSetShader(&self.todo, None);
            cx.PSSetShader(&self.mitad, None);
            cx.PSSetShaderResources(0, Some(&[Some(d.leer.clone())]));
            cx.Draw(3, 0);
            cx.CopySubresourceRegion(&d.copia, 0, 0, 0, 0, &d.sal, 0, Some(&D3D11_BOX { left: 0, top: 0, front: 0, right: ow as u32, bottom: oh as u32, back: 1 }));
            cx.Map(&d.copia, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut o = Vec::with_capacity(ow * oh);
            for y in 0..oh { o.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize) as *const [u8; 4], ow)); }
            cx.Unmap(&d.copia, 0);
            Ok((ow, oh, o))
        }
    }
}

fn subir(dev: &ID3D11Device, niveles: &[(usize, usize, Vec<[u8; 4]>)]) -> Result<ID3D11ShaderResourceView> {
    let datos: Vec<_> = niveles.iter().map(|(w, _, p)| D3D11_SUBRESOURCE_DATA { pSysMem: p.as_ptr() as _, SysMemPitch: *w as u32 * 4, SysMemSlicePitch: 0 }).collect();
    let (mut t, mut v) = (None, None);
    unsafe {
        dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: niveles[0].0 as u32, Height: niveles[0].1 as u32, MipLevels: niveles.len() as u32, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() }, Some(datos.as_ptr()), Some(&mut t))?;
        dev.CreateShaderResourceView(&t.unwrap().cast::<ID3D11Resource>()?, None, Some(&mut v))?;
    }
    Ok(v.unwrap())
}
