#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem="windows")]
use eframe::egui::{self,Color32,Vec2,Pos2,Rect,Sense,TextureHandle,TextureOptions,ColorImage};
use resvg::{usvg,tiny_skia};
use std::{path::{Path,PathBuf},fs,io::Read,process::{Command,Stdio},time::{Instant,Duration},thread,sync::mpsc};
#[cfg(windows)] use std::os::windows::process::CommandExt;
fn render(path:&Path)->Result<ColorImage,String>{render_at(path,None)}
fn render_at(path:&Path,target:Option<[u32;2]>)->Result<ColorImage,String>{
 let mut data=Vec::new();
 fs::File::open(path).map_err(|e|e.to_string())?.take(134217729).read_to_end(&mut data).map_err(|e|e.to_string())?;
 if data.len()>134217728{return Err("Файл больше 128 МБ".into())}
 let ext=path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
 if ext=="svg"||ext=="svgz"{
  let mut opt=usvg::Options::default();
  opt.fontdb_mut().load_system_fonts();
  opt.image_href_resolver.resolve_string=Box::new(|_,_|None);
  let t=usvg::Tree::from_data(&data,&opt).map_err(|e|e.to_string())?;
  let (w,h)=(t.size().width(),t.size().height());
  let s=if let Some([tw,th])=target{(tw as f32/w).min(th as f32/h)}else{(4096./w.max(h)).min(4.)};
  let (w,h)=((w*s).ceil().max(1.) as u32,(h*s).ceil().max(1.) as u32);
  let mut p=tiny_skia::Pixmap::new(w,h).ok_or("Слишком большое изображение")?;
  resvg::render(&t,tiny_skia::Transform::from_scale(s,s),&mut p.as_mut());
  return Ok(ColorImage::from_rgba_premultiplied([w as usize,h as usize],p.data()))
 }
 if !["ai","eps","pdf"].contains(&ext.as_str()){return Err("Выберите SVG, AI, EPS или PDF".into())}
 let data=if data.starts_with(&[0xC5,0xD0,0xD3,0xC6]){
  if data.len()<30{return Err("Некорректный заголовок EPS".into())}
  let a=u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
  let n=u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
  data.get(a..a.checked_add(n).ok_or("Некорректный заголовок EPS")?).ok_or("Повреждённый EPS")?
 }else{data.as_slice()};
 let pdf=data.iter().take(1024).copied().collect::<Vec<_>>().windows(5).any(|s|s==b"%PDF-");
 if !pdf&&!data.starts_with(b"%!PS"){return Err("В AI нет PDF-совместимого или PostScript-представления".into())}
 let exe=std::env::current_exe().map_err(|e|e.to_string())?;
 let gs=std::env::var_os("VECTORVIEW_TEST_GS").map(PathBuf::from).unwrap_or_else(||exe.parent().unwrap().join("ghostscript").join("bin").join("gswin64c.exe"));
 if !gs.is_file(){return Err("Папка ghostscript должна находиться рядом с VectorView.exe".into())}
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
 if pdf{if let Some([w,h])=target{c.args(["-dUseCropBox","-dFIXEDMEDIA","-dPDFВписатьPage","-r72"]).arg(format!("-g{w}x{h}"));}else{c.args(["-dUseCropBox","-r144"]);}}else{
 let mut dpi=144.;let desired=target.map(|[w,h]|w.max(h) as f64).unwrap_or(4096.);let cap=if target.is_some(){2400.}else{300.};
 for line in data.split(|b|*b==10||*b==13){
 if let Some(b)=line.strip_prefix(b"%%BoundingBox:").or_else(||line.strip_prefix(b"%%HiResBoundingBox:")){
 if let Ok(s)=std::str::from_utf8(b){let v:Vec<f64>=s.split_whitespace().filter_map(|x|x.parse().ok()).collect();if v.len()==4{let edge=(v[2]-v[0]).max(v[3]-v[1]);if edge.is_finite()&&edge>0.{dpi=(desired*72./edge).min(cap);}}}
 }}
 if dpi<1.{return Err("Слишком большая область EPS".into())}
 c.arg("-dEPSCrop").arg(format!("-r{dpi:.3}"));
 }
 c.arg("-f").arg(input);
 #[cfg(windows)] c.creation_flags(0x08000000);
 let mut child=c.spawn().map_err(|e|e.to_string())?;
 let start=Instant::now();
 loop{if let Some(s)=child.try_wait().map_err(|e|e.to_string())?{if !s.success(){return Err("Не удалось отрисовать файл".into())}break}
 if start.elapsed()>Duration::from_secs(30){let _=child.kill();let _=child.wait();return Err("Превышено время обработки".into())}thread::sleep(Duration::from_millis(40));}
 let output=dir.path().join("preview.png");
 let reader=image::ImageReader::open(&output).map_err(|e|e.to_string())?;
 let (w,h)=reader.into_dimensions().map_err(|e|e.to_string())?;
 if u64::from(w)*u64::from(h)>40000000{return Err("Слишком большое превью".into())}
 let i=image::open(output).map_err(|e|e.to_string())?;let i=if target.is_none()&&(w>4096||h>4096){i.resize(4096,4096,image::imageops::FilterType::Lanczos3)}else{i};let i=i.into_rgba8();
 Ok(ColorImage::from_rgba_unmultiplied([i.width() as usize,i.height() as usize],i.as_raw()))
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum ExportFormat{Png,Jpeg,Webp,Tiff,Bmp}
impl ExportFormat{
 const ALL:[Self;5]=[Self::Png,Self::Jpeg,Self::Webp,Self::Tiff,Self::Bmp];
 fn label(self)->&'static str{match self{Self::Png=>"PNG",Self::Jpeg=>"JPEG",Self::Webp=>"WebP",Self::Tiff=>"TIFF",Self::Bmp=>"BMP"}}
 fn ext(self)->&'static str{match self{Self::Png=>"png",Self::Jpeg=>"jpg",Self::Webp=>"webp",Self::Tiff=>"tiff",Self::Bmp=>"bmp"}}
 fn alpha(self)->bool{matches!(self,Self::Png|Self::Webp|Self::Tiff)}
 fn image_format(self)->image::ImageFormat{match self{Self::Png=>image::ImageFormat::Png,Self::Jpeg=>image::ImageFormat::Jpeg,Self::Webp=>image::ImageFormat::WebP,Self::Tiff=>image::ImageFormat::Tiff,Self::Bmp=>image::ImageFormat::Bmp}}
}
#[derive(Clone)]
struct ExportSettings{format:ExportFormat,width:u32,height:u32,ratio:f64,quality:u8,background:u8}
impl Default for ExportSettings{fn default()->Self{Self{format:ExportFormat::Png,width:1920,height:1080,ratio:16./9.,quality:95,background:0}}}
fn export_file(source:&Path,dest:&Path,opt:&ExportSettings)->Result<(),String>{
 let [w,h]=[opt.width,opt.height];
 if w==0||h==0||w>8192||h>8192||u64::from(w)*u64::from(h)>40000000{return Err("Допустимо до 8192 пикселей по стороне и до 40 Мп".into())}
 if source==dest || (dest.exists()&&fs::canonicalize(source).ok()==fs::canonicalize(dest).ok()){return Err("Нельзя перезаписать исходный файл".into())}
 let preview=render_at(source,Some([w,h]))?;
 let raw:Vec<u8>=preview.pixels.iter().flat_map(|p|p.to_srgba_unmultiplied()).collect();
 let mut rgba=image::RgbaImage::from_raw(preview.size[0] as u32,preview.size[1] as u32,raw).ok_or("Ошибка изображения")?;
 if rgba.dimensions()!=(w,h){rgba=image::imageops::resize(&rgba,w,h,image::imageops::FilterType::Lanczos3);}
 let bg=if opt.background==2{[24,24,24]}else{[255,255,255]};
 if !opt.format.alpha()||opt.background!=0{for p in rgba.pixels_mut(){let a=u32::from(p.0[3]);for i in 0..3{p.0[i]=((u32::from(p.0[i])*a+u32::from(bg[i])*(255-a)+127)/255) as u8;}p.0[3]=255;}}
 let mut out=tempfile::NamedTempFile::new_in(dest.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."))).map_err(|e|e.to_string())?;
 if opt.format==ExportFormat::Jpeg{let rgb=image::DynamicImage::ImageRgba8(rgba).into_rgb8();image::codecs::jpeg::JpegEncoder::new_with_quality(out.as_file_mut(),opt.quality).encode_image(&rgb).map_err(|e|e.to_string())?;}
 else{let img=if opt.format==ExportFormat::Bmp{image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).into_rgb8())}else{image::DynamicImage::ImageRgba8(rgba)};img.write_to(out.as_file_mut(),opt.format.image_format()).map_err(|e|e.to_string())?;}
 out.persist(dest).map_err(|e|e.to_string())?;
 Ok(())
}
struct Tab{path:Option<PathBuf>,tex:Option<TextureHandle>,rx:Option<mpsc::Receiver<Result<ColorImage,String>>>,error:String,zoom:f32,pan:Vec2,fit:bool,bg:u8}
impl Default for Tab{fn default()->Self{Self{path:None,tex:None,rx:None,error:String::new(),zoom:1.,pan:Vec2::ZERO,fit:true,bg:0}}}
struct App{tabs:Vec<Tab>,active:Option<usize>,path:Option<PathBuf>,tex:Option<TextureHandle>,rx:Option<mpsc::Receiver<Result<ColorImage,String>>>,error:String,zoom:f32,pan:Vec2,fit:bool,bg:u8,export_open:bool,export:ExportSettings,export_rx:Option<mpsc::Receiver<Result<PathBuf,String>>>,notice:String}
impl App{
 fn take_current(&mut self)->Tab{
  Tab{path:self.path.take(),tex:self.tex.take(),rx:self.rx.take(),error:std::mem::take(&mut self.error),zoom:std::mem::replace(&mut self.zoom,1.),pan:std::mem::replace(&mut self.pan,Vec2::ZERO),fit:std::mem::replace(&mut self.fit,true),bg:std::mem::replace(&mut self.bg,0)}
 }
 fn park(&mut self){if let Some(i)=self.active.take(){let t=self.take_current();self.tabs[i]=t;}}
 fn switch(&mut self,i:usize){
  if self.active==Some(i)||i>=self.tabs.len(){return}
  self.park();
  let t=std::mem::take(&mut self.tabs[i]);
  self.path=t.path;self.tex=t.tex;self.rx=t.rx;self.error=t.error;self.zoom=t.zoom;self.pan=t.pan;self.fit=t.fit;self.bg=t.bg;self.active=Some(i);self.export_open=false;
 }
 fn close(&mut self,i:usize){
  if i>=self.tabs.len(){return}
  if self.active==Some(i){self.park();self.tabs.remove(i);self.export_open=false;if !self.tabs.is_empty(){self.switch(i.min(self.tabs.len()-1));}}
  else{self.tabs.remove(i);if let Some(a)=self.active{if i<a{self.active=Some(a-1);}}}
 }
 fn open(&mut self,path:PathBuf,ctx:&egui::Context){
  if self.path.as_ref()==Some(&path){return}
  if let Some(i)=self.tabs.iter().position(|t|t.path.as_ref()==Some(&path)){self.switch(i);return}
  if self.tabs.len()>=16{self.notice="Можно открыть до 16 вкладок одновременно".into();return}
  self.park();self.tabs.push(Tab::default());self.active=Some(self.tabs.len()-1);self.export_open=false;self.load(path,ctx);
 }
 fn load(&mut self,path:PathBuf,ctx:&egui::Context){self.path=Some(path.clone());self.tex=None;self.error.clear();self.fit=true;self.pan=Vec2::ZERO;let(tx,rx)=mpsc::channel();self.rx=Some(rx);let ctx=ctx.clone();thread::spawn(move||{let _=tx.send(render(&path));ctx.request_repaint();});}
 fn choose(&mut self,ctx:&egui::Context){if let Some(paths)=rfd::FileDialog::new().add_filter("Векторные файлы",&["svg","svgz","ai","eps","pdf"]).pick_files(){for p in paths{self.open(p,ctx);}}}
 fn change(&mut self,f:f32){self.fit=false;self.zoom=(self.zoom*f).clamp(0.002,16.);}
 fn reset(&mut self){self.fit=true;self.pan=Vec2::ZERO;}

 fn show_export(&mut self){
  if let Some(t)=&self.tex{let [w,h]=t.size();self.export.width=w as u32;self.export.height=h as u32;self.export.ratio=w as f64/h as f64;self.export_open=true;}
 }
 fn export_dialog(&mut self,ctx:&egui::Context){
  if !self.export_open{return}
  let mut open=self.export_open;
  let mut save=false;
  egui::Window::new("Экспорт изображения").collapsible(false).resizable(false).open(&mut open).show(ctx,|ui|{
    ui.set_min_width(310.);
    egui::Grid::new("export_grid").num_columns(2).spacing([16.,10.]).show(ui,|ui|{
     ui.label("Формат");egui::ComboBox::from_id_salt("format").selected_text(self.export.format.label()).show_ui(ui,|ui|{for f in ExportFormat::ALL{ui.selectable_value(&mut self.export.format,f,f.label());}});ui.end_row();
     ui.label("Ширина, px");if ui.add(egui::DragValue::new(&mut self.export.width).range(1..=8192)).changed(){self.export.height=(self.export.width as f64/self.export.ratio).round().clamp(1.,8192.) as u32;}ui.end_row();
     ui.label("Высота, px");if ui.add(egui::DragValue::new(&mut self.export.height).range(1..=8192)).changed(){self.export.width=(self.export.height as f64*self.export.ratio).round().clamp(1.,8192.) as u32;}ui.end_row();
     ui.label("Фон");if !self.export.format.alpha()&&self.export.background==0{self.export.background=1;}
     egui::ComboBox::from_id_salt("export_bg").selected_text(["Прозрачный","Белый","Тёмный"][self.export.background as usize]).show_ui(ui,|ui|{if self.export.format.alpha(){ui.selectable_value(&mut self.export.background,0,"Прозрачный");}ui.selectable_value(&mut self.export.background,1,"Белый");ui.selectable_value(&mut self.export.background,2,"Тёмный");});ui.end_row();
     if self.export.format==ExportFormat::Webp{ui.label("Сжатие");ui.label("Без потерь");ui.end_row();}
     if self.export.format==ExportFormat::Jpeg{ui.label("Качество");ui.add(egui::Slider::new(&mut self.export.quality,1..=100));ui.end_row();}
    });
    ui.horizontal(|ui|{for n in [1080u32,1920,2560,3840,4096]{if ui.small_button(format!("{n}")).clicked(){if self.export.ratio>=1.{self.export.width=n;self.export.height=(n as f64/self.export.ratio).round().max(1.) as u32;}else{self.export.height=n;self.export.width=(n as f64*self.export.ratio).round().max(1.) as u32;}}}});
    ui.weak("Пропорции сохраняются. Повторный рендеринг исходника.");
    let valid=u64::from(self.export.width)*u64::from(self.export.height)<=40000000&&self.export.width<=8192&&self.export.height<=8192;
    if !valid{ui.colored_label(Color32::LIGHT_RED,"Максимум 40 Мп");}
    ui.add_space(8.);
    if ui.add_enabled(valid,egui::Button::new("Сохранить…")).clicked(){save=true;}
  });
  self.export_open=open;
  if save{if let Some(src)=self.path.clone(){
    let opt=self.export.clone();let stem=src.file_stem().unwrap_or_default().to_string_lossy();
    let mut dialog=rfd::FileDialog::new().add_filter(opt.format.label(),&[opt.format.ext()]).set_file_name(format!("{}.{}",stem,opt.format.ext()));
    if let Some(p)=src.parent(){dialog=dialog.set_directory(p);}
    if let Some(mut dest)=dialog.save_file(){dest.set_extension(opt.format.ext());let(tx,rx)=mpsc::channel();self.export_rx=Some(rx);self.export_open=false;self.notice="Экспорт…".into();let ctx=ctx.clone();thread::spawn(move||{let r=export_file(&src,&dest,&opt).map(|_|dest);let _=tx.send(r);ctx.request_repaint();});}
  }}
 }

}
impl eframe::App for App{
 fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
 if let Some(result)=self.rx.as_ref().and_then(|r|r.try_recv().ok()){self.rx=None;match result{Ok(i)=>self.tex=Some(ctx.load_texture("image",i,TextureOptions::LINEAR)),Err(e)=>self.error=e}}
 if let Some(result)=self.export_rx.as_ref().and_then(|r|r.try_recv().ok()){self.export_rx=None;self.notice=match result{Ok(p)=>format!("Сохранено: {}",p.display()),Err(e)=>format!("Ошибка экспорта: {e}")};}
 if ctx.input(|i|i.modifiers.ctrl&&i.key_pressed(egui::Key::S))&&self.tex.is_some()&&self.export_rx.is_none(){self.show_export();}
 let dropped=ctx.input(|i|i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect::<Vec<_>>());for p in dropped{self.open(p,ctx);}
 if ctx.input(|i|i.modifiers.ctrl&&i.key_pressed(egui::Key::W)){if let Some(a)=self.active{self.close(a);}}
 if ctx.input(|i|i.modifiers.ctrl&&i.key_pressed(egui::Key::Tab)){if let Some(a)=self.active{let back=ctx.input(|i|i.modifiers.shift);let n=self.tabs.len();if n>0{self.switch(if back{(a+n-1)%n}else{(a+1)%n});}}}
 if ctx.input(|i|i.modifiers.ctrl&&i.key_pressed(egui::Key::O)){self.choose(ctx);}
 if ctx.input(|i|i.key_pressed(egui::Key::F)){self.reset();}
 egui::TopBottomPanel::top("tools").show(ctx,|ui|{ui.add_space(5.);ui.horizontal(|ui|{
 ui.strong("VectorView");ui.separator();if ui.button("Открыть…").clicked(){self.choose(ctx);}
 if ui.add_enabled(self.tex.is_some()&&self.export_rx.is_none(),egui::Button::new("Экспорт…")).on_hover_text("Ctrl+S").clicked(){self.show_export();}
 if ui.button("Обновить").clicked(){if let Some(p)=self.path.clone(){self.load(p,ctx);}}
 ui.separator();if ui.button("-").clicked(){self.change(0.8);}
 ui.label(format!("{:.0}%",self.zoom*100.));if ui.button("+").clicked(){self.change(1.25);}
 if ui.button("Вписать").clicked(){self.reset();}if ui.button("100%").clicked(){self.fit=false;self.zoom=1.;self.pan=Vec2::ZERO;}
 ui.separator();egui::ComboBox::from_id_salt("bg").selected_text(["Шахматка","Белый","Тёмный"][self.bg as usize]).show_ui(ui,|ui|{ui.selectable_value(&mut self.bg,0,"Шахматка");ui.selectable_value(&mut self.bg,1,"Белый");ui.selectable_value(&mut self.bg,2,"Тёмный");});
 });ui.add_space(5.);});
 if !self.tabs.is_empty(){
  let mut go=None;let mut close=None;
  egui::TopBottomPanel::top("tabs").show(ctx,|ui|{
   ui.add_space(3.);
   egui::ScrollArea::horizontal().auto_shrink([false,true]).show(ui,|ui|{
    ui.horizontal(|ui|{
     for i in 0..self.tabs.len(){
      let selected=self.active==Some(i);let path=if selected{self.path.as_ref()}else{self.tabs[i].path.as_ref()};
      let full=path.map(|p|p.to_string_lossy().into_owned()).unwrap_or_default();
      let name=path.and_then(|p|p.file_name()).map(|x|x.to_string_lossy().into_owned()).unwrap_or_else(||"Файл".into());
      let short=if name.chars().count()>30{format!("{}…",name.chars().take(29).collect::<String>())}else{name};
      if ui.selectable_label(selected,short).on_hover_text(full).clicked(){go=Some(i);}
      if ui.small_button("×").on_hover_text("Закрыть вкладку").clicked(){close=Some(i);}
      ui.separator();
     }
     if ui.small_button("+").on_hover_text("Открыть файлы").clicked(){go=Some(usize::MAX);}
    });
   });ui.add_space(3.);
  });
  if let Some(i)=close{self.close(i);}else if let Some(i)=go{if i==usize::MAX{self.choose(ctx);}else{self.switch(i);}}
 }
 egui::TopBottomPanel::bottom("status").show(ctx,|ui|{ui.horizontal(|ui|{ui.label(self.path.as_ref().and_then(|p|p.file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or("Файл не открыт".into()));if self.rx.is_some()||self.export_rx.is_some(){ui.spinner();}if let Some(t)=&self.tex{let [w,h]=t.size();ui.label(format!("{w} × {h} px"));}ui.weak("Колесо: масштаб · Перетаскивание: перемещение · F: вписать");});});
 if !self.notice.is_empty(){egui::TopBottomPanel::bottom("export_status").show(ctx,|ui|{ui.horizontal(|ui|{ui.label(&self.notice);if ui.small_button("×").clicked(){self.notice.clear();}});});}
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
 }else{let s=if !self.error.is_empty(){self.error.as_str()}else if self.rx.is_some(){"Обработка…"}else{"SVG / AI / EPS\nПеретащите файл сюда или нажмите Ctrl+O"};painter.text(canvas.center(),egui::Align2::CENTER_CENTER,s,egui::FontId::proportional(20.),Color32::LIGHT_GRAY);}
 });
 self.export_dialog(ctx);
 }
}
fn main()->eframe::Result<()>{
 eframe::run_native("VectorView",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1000.,700.]).with_min_inner_size([850.,350.]),..Default::default()},Box::new(|cc|{cc.egui_ctx.set_visuals(egui::Visuals::dark());if let Some(windir)=std::env::var_os("WINDIR"){if let Ok(bytes)=fs::read(PathBuf::from(windir).join("Fonts").join("segoeui.ttf")){let mut fonts=egui::FontDefinitions::default();fonts.font_data.insert("segoe".into(),egui::FontData::from_owned(bytes).into());fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0,"segoe".into());fonts.families.entry(egui::FontFamily::Monospace).or_default().push("segoe".into());cc.egui_ctx.set_fonts(fonts);}}let mut app=App{tabs:Vec::new(),active:None,path:None,tex:None,rx:None,error:String::new(),zoom:1.,pan:Vec2::ZERO,fit:true,bg:0,export_open:false,export:ExportSettings::default(),export_rx:None,notice:String::new()};for p in std::env::args_os().skip(1){app.open(p.into(),&cc.egui_ctx);}Ok(Box::new(app))}))
}
#[cfg(test)] mod tests{use super::*;#[test]fn svg(){let d=tempfile::tempdir().unwrap();let p=d.path().join("test.svg");fs::write(&p,r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><circle cx="50" cy="50" r="25" fill="red"/></svg>"#).unwrap();let i=render(&p).unwrap();assert_eq!(i.size,[400,400]);assert!(i.pixels.iter().any(|x|x.a()==0));}#[test]fn eps(){if std::env::var_os("VECTORVIEW_TEST_GS").is_none(){return}let d=tempfile::tempdir().unwrap();let p=d.path().join("test.eps");fs::write(&p,b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n1 0 0 setrgbcolor 10 10 50 50 rectfill showpage\n").unwrap();assert!(render(&p).is_ok());}}

#[cfg(test)] mod export_tests{use super::*;#[test]fn formats(){let d=tempfile::tempdir().unwrap();let src=d.path().join("source.svg");fs::write(&src,r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect x="10" y="10" width="40" height="20" fill="red"/></svg>"#).unwrap();for format in ExportFormat::ALL{let opt=ExportSettings{format,width:240,height:120,ratio:2.,quality:90,background:0};let dest=d.path().join(format!("result.{}",format.ext()));export_file(&src,&dest,&opt).unwrap();let im=image::open(dest).unwrap().to_rgba8();assert_eq!(im.dimensions(),(240,120));assert_eq!(im.get_pixel(0,0)[3],if format.alpha(){0}else{255});}}}
