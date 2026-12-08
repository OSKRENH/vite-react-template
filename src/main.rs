#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem="windows")]
use eframe::egui::{self,Color32,Vec2,Pos2,Rect,Sense,TextureHandle,TextureOptions,ColorImage};
use resvg::{usvg,tiny_skia};
use std::{path::{Path,PathBuf},fs,io::Read,process::{Command,Stdio},time::{Instant,Duration},thread,sync::mpsc};
#[cfg(windows)] use std::os::windows::process::CommandExt;
fn render(path:&Path)->Result<ColorImage,String>{
 let mut data=Vec::new();
 fs::File::open(path).map_err(|e|e.to_string())?.take(134217729).read_to_end(&mut data).map_err(|e|e.to_string())?;
 if data.len()>134217728{return Err("File exceeds 128 MB".into())}
 let ext=path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
 if ext=="svg"||ext=="svgz"{
  let mut opt=usvg::Options::default();
  opt.fontdb_mut().load_system_fonts();
  opt.image_href_resolver.resolve_string=Box::new(|_,_|None);
  let t=usvg::Tree::from_data(&data,&opt).map_err(|e|e.to_string())?;
  let (w,h)=(t.size().width(),t.size().height());
  let s=(4096./w.max(h)).min(4.);
  let (w,h)=((w*s).ceil().max(1.) as u32,(h*s).ceil().max(1.) as u32);
  let mut p=tiny_skia::Pixmap::new(w,h).ok_or("Image too large")?;
  resvg::render(&t,tiny_skia::Transform::from_scale(s,s),&mut p.as_mut());
  return Ok(ColorImage::from_rgba_premultiplied([w as usize,h as usize],p.data()))
 }
 if !["ai","eps","pdf"].contains(&ext.as_str()){return Err("Choose SVG, AI, EPS or PDF".into())}
 let data=if data.starts_with(&[0xC5,0xD0,0xD3,0xC6]){
  if data.len()<30{return Err("Invalid EPS header".into())}
  let a=u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
  let n=u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
  data.get(a..a.checked_add(n).ok_or("Invalid EPS header")?).ok_or("Truncated EPS")?
 }else{data.as_slice()};
 let pdf=data.iter().take(1024).copied().collect::<Vec<_>>().windows(5).any(|s|s==b"%PDF-");
 if !pdf&&!data.starts_with(b"%!PS"){return Err("AI file has no PDF-compatible or PostScript preview".into())}
 let exe=std::env::current_exe().map_err(|e|e.to_string())?;
 let gs=std::env::var_os("VECTORVIEW_TEST_GS").map(PathBuf::from).unwrap_or_else(||exe.parent().unwrap().join("ghostscript").join("bin").join("gswin64c.exe"));
 if !gs.is_file(){return Err("Keep the ghostscript folder next to VectorView.exe".into())}
 let dir=tempfile::tempdir().map_err(|e|e.to_string())?;
 let input=if pdf{"input.pdf"}else{"input.eps"};
 fs::write(dir.path().join(input),data).map_err(|e|e.to_string())?;
 let log=fs::File::create(dir.path().join("render.log")).map_err(|e|e.to_string())?;
 let mut c=Command::new(&gs);
 c.current_dir(dir.path()).env_remove("GS_OPTIONS").env_remove("GS_LIB").env_remove("GS_FONTPATH").env_remove("GS_DLL")
 .stdin(Stdio::null()).stdout(Stdio::from(log.try_clone().map_err(|e|e.to_string())?)).stderr(Stdio::from(log))
 .args(["-dSAFER","-dBATCH","-dNOPAUSE","-dFirstPage=1","-dLastPage=1","-sDEVICE=pngalpha","-dTextAlphaBits=4","-dGraphicsAlphaBits=4","-sOutputFile=preview.png"]);
 if let Some(root)=gs.parent().and_then(Path::parent){
 let dirs=[root.join("Resource/Init"),root.join("lib"),root.join("Resource/Font"),root.join("fonts")];
 if let Ok(p)=std::env::join_paths(dirs.iter().filter(|p|p.is_dir())){if !p.is_empty(){c.env("GS_LIB",p);}}
 }
 if pdf{c.args(["-dUseCropBox","-r144"]);}else{
 let mut dpi=144.;
 for line in data.split(|b|*b==10||*b==13){
 if let Some(b)=line.strip_prefix(b"%%BoundingBox:").or_else(||line.strip_prefix(b"%%HiResBoundingBox:")){
 if let Ok(s)=std::str::from_utf8(b){let v:Vec<f64>=s.split_whitespace().filter_map(|x|x.parse().ok()).collect();if v.len()==4{let edge=(v[2]-v[0]).max(v[3]-v[1]);if edge.is_finite()&&edge>0.{dpi=(4096.*72./edge).min(300.);}}}
 }}
 if dpi<1.{return Err("EPS bounding box too large".into())}
 c.arg("-dEPSCrop").arg(format!("-r{dpi:.3}"));
 }
 c.arg("-f").arg(input);
 #[cfg(windows)] c.creation_flags(0x08000000);
 let mut child=c.spawn().map_err(|e|e.to_string())?;
 let start=Instant::now();
 loop{if let Some(s)=child.try_wait().map_err(|e|e.to_string())?{if !s.success(){return Err("Cannot render file".into())}break}
 if start.elapsed()>Duration::from_secs(30){let _=child.kill();let _=child.wait();return Err("Render timed out".into())}thread::sleep(Duration::from_millis(40));}
 let output=dir.path().join("preview.png");
 let reader=image::ImageReader::open(&output).map_err(|e|e.to_string())?;
 let (w,h)=reader.into_dimensions().map_err(|e|e.to_string())?;
 if u64::from(w)*u64::from(h)>40000000{return Err("Preview too large".into())}
 let i=image::open(output).map_err(|e|e.to_string())?.resize(4096,4096,image::imageops::FilterType::Lanczos3).into_rgba8();
 Ok(ColorImage::from_rgba_unmultiplied([i.width() as usize,i.height() as usize],i.as_raw()))
}
struct App{path:Option<PathBuf>,tex:Option<TextureHandle>,rx:Option<mpsc::Receiver<Result<ColorImage,String>>>,error:String,zoom:f32,pan:Vec2,fit:bool,bg:u8}
impl App{
 fn open(&mut self,path:PathBuf,ctx:&egui::Context){self.path=Some(path.clone());self.tex=None;self.error.clear();self.fit=true;self.pan=Vec2::ZERO;let(tx,rx)=mpsc::channel();self.rx=Some(rx);let ctx=ctx.clone();thread::spawn(move||{let _=tx.send(render(&path));ctx.request_repaint();});}
 fn choose(&mut self,ctx:&egui::Context){if let Some(p)=rfd::FileDialog::new().add_filter("Vector files",&["svg","svgz","ai","eps","pdf"]).pick_file(){self.open(p,ctx)}}
 fn change(&mut self,f:f32){self.fit=false;self.zoom=(self.zoom*f).clamp(0.002,16.);}
 fn reset(&mut self){self.fit=true;self.pan=Vec2::ZERO;}
}
impl eframe::App for App{
 fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
 if let Some(result)=self.rx.as_ref().and_then(|r|r.try_recv().ok()){self.rx=None;match result{Ok(i)=>self.tex=Some(ctx.load_texture("image",i,TextureOptions::LINEAR)),Err(e)=>self.error=e}}
 if let Some(p)=ctx.input(|i|i.raw.dropped_files.iter().find_map(|f|f.path.clone())){self.open(p,ctx);}
 if ctx.input(|i|i.modifiers.ctrl&&i.key_pressed(egui::Key::O)){self.choose(ctx);}
 if ctx.input(|i|i.key_pressed(egui::Key::F)){self.reset();}
 egui::TopBottomPanel::top("tools").show(ctx,|ui|{ui.add_space(5.);ui.horizontal(|ui|{
 ui.strong("VectorView");ui.separator();if ui.button("Open...").clicked(){self.choose(ctx);}
 if ui.button("Reload").clicked(){if let Some(p)=self.path.clone(){self.open(p,ctx);}}
 ui.separator();if ui.button("-").clicked(){self.change(0.8);}
 ui.label(format!("{:.0}%",self.zoom*100.));if ui.button("+").clicked(){self.change(1.25);}
 if ui.button("Fit").clicked(){self.reset();}if ui.button("100%").clicked(){self.fit=false;self.zoom=1.;self.pan=Vec2::ZERO;}
 ui.separator();egui::ComboBox::from_id_salt("bg").selected_text(["Checker","White","Dark"][self.bg as usize]).show_ui(ui,|ui|{ui.selectable_value(&mut self.bg,0,"Checker");ui.selectable_value(&mut self.bg,1,"White");ui.selectable_value(&mut self.bg,2,"Dark");});
 });ui.add_space(5.);});
 egui::TopBottomPanel::bottom("status").show(ctx,|ui|{ui.horizontal(|ui|{ui.label(self.path.as_ref().and_then(|p|p.file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or("No file".into()));if self.rx.is_some(){ui.spinner();}ui.weak("Wheel: zoom / Drag: pan / F: fit");});});
 egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_gray(23))).show(ctx,|ui|{
 let(canvas,response)=ui.allocate_exact_size(ui.available_size(),Sense::click_and_drag());let painter=ui.painter_at(canvas);
 if let Some(t)=self.tex.clone(){
 let size=t.size_vec2();if self.fit{self.zoom=((canvas.width()-40.).max(1.)/size.x).min((canvas.height()-40.).max(1.)/size.y).clamp(0.002,16.);}
 if response.dragged(){self.fit=false;self.pan+=response.drag_delta();}
 if response.hovered(){let scroll=ctx.input(|i|i.raw_scroll_delta.y);if scroll!=0.{let old=self.zoom;let cursor=ctx.input(|i|i.pointer.hover_pos()).unwrap_or(canvas.center());self.change((scroll*0.0025).exp());self.pan+=(cursor-canvas.center()-self.pan)*(1.-self.zoom/old);}}
 if response.double_clicked(){self.reset();}
 let r=Rect::from_center_size(canvas.center()+self.pan,size*self.zoom);let vis=r.intersect(canvas);
 if vis.is_positive(){painter.rect_filled(vis,0.,match self.bg{0=>Color32::from_gray(185),1=>Color32::WHITE,_=>Color32::from_gray(38)});
 if self.bg==0{let c=12.;for y in ((vis.top()-r.top())/c).floor() as i32..((vis.bottom()-r.top())/c).ceil() as i32{for x in ((vis.left()-r.left())/c).floor() as i32..((vis.right()-r.left())/c).ceil() as i32{if (x+y)%2==0{painter.rect_filled(Rect::from_min_size(r.min+Vec2::new(x as f32*c,y as f32*c),Vec2::splat(c)).intersect(vis),0.,Color32::from_gray(225));}}}}
 painter.image(t.id(),r,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);}
 }else{let s=if !self.error.is_empty(){self.error.as_str()}else if self.rx.is_some(){"Rendering..."}else{"SVG / AI / EPS\nDrop a file here or press Ctrl+O"};painter.text(canvas.center(),egui::Align2::CENTER_CENTER,s,egui::FontId::proportional(20.),Color32::LIGHT_GRAY);}
 });
 }
}
fn main()->eframe::Result<()>{
 eframe::run_native("VectorView",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1000.,700.]).with_min_inner_size([570.,350.]),..Default::default()},Box::new(|cc|{cc.egui_ctx.set_visuals(egui::Visuals::dark());let mut app=App{path:None,tex:None,rx:None,error:String::new(),zoom:1.,pan:Vec2::ZERO,fit:true,bg:0};if let Some(p)=std::env::args_os().nth(1){app.open(p.into(),&cc.egui_ctx);}Ok(Box::new(app))}))
}
#[cfg(test)] mod tests{use super::*;#[test]fn svg(){let d=tempfile::tempdir().unwrap();let p=d.path().join("test.svg");fs::write(&p,r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><circle cx="50" cy="50" r="25" fill="red"/></svg>"#).unwrap();let i=render(&p).unwrap();assert_eq!(i.size,[400,400]);assert!(i.pixels.iter().any(|x|x.a()==0));}#[test]fn eps(){if std::env::var_os("VECTORVIEW_TEST_GS").is_none(){return}let d=tempfile::tempdir().unwrap();let p=d.path().join("test.eps");fs::write(&p,b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n1 0 0 setrgbcolor 10 10 50 50 rectfill showpage\n").unwrap();assert!(render(&p).is_ok());}}
