//! Experimental input gate, scoped to the observed LARP AMD 4.6.1 host image.
//! Never blocks input system-wide, edits game memory, or disables achievement hooks.
//! Unknown host / altered imports => no patch. The overlay polls its own Win32 imports.
use super::{images, log, patch_if, protection, read_slot};
use crate::win::*;
use std::ffi::{c_void,CStr};
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};
use std::sync::{Mutex,OnceLock};
use std::time::{Duration,Instant};

// Inspected from bin/larp.exe in the tested AMD 4.6.1 distribution.
const HOST_SIZE:usize=0x02d8e000;
const HOST_TIMESTAMP:u32=0x6b17cba9;
const DATA_RVA:usize=0x00cd3000;
const DATA_SIZE:usize=0x02053a80;
static HOST:AtomicUsize=AtomicUsize::new(0);
static GAME:AtomicUsize=AtomicUsize::new(0);
static ESCAPE:AtomicBool=AtomicBool::new(false);
static ORIG_KEY:AtomicUsize=AtomicUsize::new(0);
static ORIG_RAW:AtomicUsize=AtomicUsize::new(0);
static ORIG_PAD:AtomicUsize=AtomicUsize::new(0);
static ORIG_DISPATCH:AtomicUsize=AtomicUsize::new(0);
static ORIG_PROC:AtomicUsize=AtomicUsize::new(0);
static SDL_BUTTON:AtomicUsize=AtomicUsize::new(0);
static SDL_AXIS:AtomicUsize=AtomicUsize::new(0);
static SDL_BUTTON_HOOKED:AtomicBool=AtomicBool::new(false);
static SDL_AXIS_HOOKED:AtomicBool=AtomicBool::new(false);
static SDL_REPORTED:AtomicBool=AtomicBool::new(false);

fn active()->bool {
    let h=GAME.load(Ordering::Acquire);
    h!=0 && unsafe{GetForegroundWindow()} as usize==h
}
pub fn installed()->bool {HOST.load(Ordering::Acquire)!=0}
pub fn set(game:HANDLE){
    let h=if HOST.load(Ordering::Acquire)!=0{game as usize}else{0};
    let before=GAME.swap(h,Ordering::AcqRel);
    if before!=h {log(if h==0{"input lock: released"}else{"input lock: active (host input only)"});}
}
pub struct EscapeBypass;
impl Drop for EscapeBypass {fn drop(&mut self){ESCAPE.store(false,Ordering::Release);}}
pub fn escape_bypass()->EscapeBypass {ESCAPE.store(true,Ordering::Release);EscapeBypass}
fn escape_allowed(vk:u32)->bool {vk==0x1b && ESCAPE.load(Ordering::Acquire)}

unsafe extern "system" fn key(vk:i32)->i16 {
    let f:unsafe extern "system" fn(i32)->i16=std::mem::transmute(ORIG_KEY.load(Ordering::Acquire));
    if active()&&!escape_allowed(vk as u32){0}else{f(vk)}
}
unsafe extern "system" fn pad(index:u32,out:*mut XINPUT_STATE)->u32 {
    let f:unsafe extern "system" fn(u32,*mut XINPUT_STATE)->u32=std::mem::transmute(ORIG_PAD.load(Ordering::Acquire));
    let r=f(index,out);
    if r==0&&!out.is_null()&&active(){
        // A distinct packet number makes consumers notice the neutral state.
        let packet=(*out).packet ^ 0x80000000;
        *out=XINPUT_STATE{packet,..XINPUT_STATE::default()};
    }
    r
}
// RAWINPUTHEADER is 24 bytes on Win64. Preserve headers and release events.
// Convert key/button presses into releases so held state is not latched by the host.
fn filter_raw(data:&mut [u8],allow_escape:bool){
    if data.len()<24{return;}
    let ty=u32::from_le_bytes(data[0..4].try_into().unwrap());
    let size=u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if size>data.len(){return;}
    match ty {
        0 if size>=48=>{
            let flags=u16::from_le_bytes(data[28..30].try_into().unwrap());
            let releases=(flags&0x02aa)|((flags&0x0155)<<1);
            data[24..26].copy_from_slice(&0u16.to_le_bytes()); // relative, no absolute movement
            data[28..30].copy_from_slice(&releases.to_le_bytes());
            data[30..44].fill(0); // wheel, raw buttons, X/Y deltas
        }
        1 if size>=40=>{
            let vk=u16::from_le_bytes(data[30..32].try_into().unwrap());
            if allow_escape&&vk==0x1b{return;}
            let flags=u16::from_le_bytes(data[26..28].try_into().unwrap())|1;
            data[26..28].copy_from_slice(&flags.to_le_bytes());
            let msg=u32::from_le_bytes(data[32..36].try_into().unwrap());
            let up=if msg==0x104||msg==0x105{0x105u32}else{0x101u32};
            data[32..36].copy_from_slice(&up.to_le_bytes());
        }
        _=>{}
    }
}
unsafe extern "system" fn raw(h:HANDLE,cmd:u32,data:*mut c_void,size:*mut u32,header:u32)->u32 {
    let f:unsafe extern "system" fn(HANDLE,u32,*mut c_void,*mut u32,u32)->u32=std::mem::transmute(ORIG_RAW.load(Ordering::Acquire));
    let r=f(h,cmd,data,size,header);
    if active()&&cmd==0x10000003&&header==24&&!data.is_null()&&r>=24&&r<=1024*1024 {
        filter_raw(std::slice::from_raw_parts_mut(data.cast::<u8>(),r as usize),ESCAPE.load(Ordering::Acquire));
    }
    r
}
unsafe extern "system" fn dispatch(m:*const MSG)->isize {
    let f:unsafe extern "system" fn(*const MSG)->isize=std::mem::transmute(ORIG_DISPATCH.load(Ordering::Acquire));
    if !m.is_null()&&active()&&(*m).hwnd as usize==GAME.load(Ordering::Acquire){
        let msg=(*m).message;
        // Only input directed to the game window. Preserve release, close, focus,
        // system commands and raw-input cleanup (handled by the raw-data filter).
        if matches!(msg,0x100|0x102|0x104|0x106|0x109) && !escape_allowed((*m).wparam as u32){return 0;}
        if matches!(msg,0x200|0x201|0x203|0x204|0x206|0x207|0x209|0x20a|0x20b|0x20d|0x20e){return 0;}
    }
    f(m)
}
unsafe extern "C" fn sdl_button(p:HANDLE,b:i32)->bool {
    let f:unsafe extern "C" fn(HANDLE,i32)->bool=std::mem::transmute(SDL_BUTTON.load(Ordering::Acquire));
    if active(){false}else{f(p,b)}
}
unsafe extern "C" fn sdl_axis(p:HANDLE,b:i32)->i16 {
    let f:unsafe extern "C" fn(HANDLE,i32)->i16=std::mem::transmute(SDL_AXIS.load(Ordering::Acquire));
    if active(){0}else{f(p,b)}
}
unsafe extern "system" fn proc_lookup(m:HANDLE,n:*const u8)->*mut c_void {
    let f:unsafe extern "system" fn(HANDLE,*const u8)->*mut c_void=std::mem::transmute(ORIG_PROC.load(Ordering::Acquire));
    let ptr=f(m,n);
    if ptr.is_null()||n as usize<=0xffff{return ptr;}
    let name=CStr::from_ptr(n.cast()).to_bytes();
    if name!=b"SDL_GetGamepadButton"&&name!=b"SDL_GetGamepadAxis" {return ptr;}
    let sdl=GetModuleHandleW(wide("SDL3.dll").as_ptr());
    if sdl.is_null()||m!=sdl{return ptr;}
    match name{
        b"SDL_GetGamepadButton"=>{SDL_BUTTON.store(ptr as usize,Ordering::Release);SDL_BUTTON_HOOKED.store(true,Ordering::Release);sdl_button as *const () as *mut c_void}
        b"SDL_GetGamepadAxis"=>{SDL_AXIS.store(ptr as usize,Ordering::Release);SDL_AXIS_HOOKED.store(true,Ordering::Release);sdl_axis as *const () as *mut c_void}
        _=>ptr
    }
}

pub unsafe fn install(){
    let main=GetModuleHandleW(std::ptr::null()) as usize;
    let Some(host)=images().into_iter().find(|i|i.base==main) else{log("input lock: main image unavailable; no changes");return;};
    log(&format!("input lock: host name={} image_size=0x{:x}",host.name,host.size));
    if host.name!="larp.exe"||host.size!=HOST_SIZE{log("input lock: unsupported host; no changes");return;}
    if protection(host.base,0x200).is_none() || (host.base as *const u16).read()!=0x5a4d {return;}
    let pe=(host.base as *const u8).add(0x3c).cast::<u32>().read_unaligned() as usize;
    if pe>0x180 || ((host.base+pe) as *const u32).read_unaligned()!=0x4550 || ((host.base+pe+8) as *const u32).read_unaligned()!=HOST_TIMESTAMP {log("input lock: host fingerprint mismatch");return;}
    let u=GetModuleHandleW(wide("user32.dll").as_ptr());
    let x=GetModuleHandleW(wide("xinput1_4.dll").as_ptr());
    let k=GetModuleHandleW(wide("kernel32.dll").as_ptr());
    if u.is_null()||x.is_null()||k.is_null(){log("input lock: required libraries missing");return;}
    let spec:[(usize,HANDLE,&[u8],usize,&AtomicUsize);5]=[
        (0x9f3960,u,b"GetAsyncKeyState\0",key as *const () as usize,&ORIG_KEY),
        (0x9f3980,u,b"GetRawInputData\0",raw as *const () as usize,&ORIG_RAW),
        (0x9f3ae8,x,b"XInputGetState\0",pad as *const () as usize,&ORIG_PAD),
        (0x9f3a58,u,b"DispatchMessageW\0",dispatch as *const () as usize,&ORIG_DISPATCH),
        (0x9f3878,k,b"GetProcAddress\0",proc_lookup as *const () as usize,&ORIG_PROC),
    ];
    let mut plan=Vec::new();
    for (rva,dll,name,hook,store) in spec {
        let slot=host.base+rva;
        let expected=GetProcAddress(dll,name.as_ptr()) as usize;
        if expected==0||read_slot(slot)!=Some(expected){log("input lock: import mismatch; no changes");return;}
        store.store(expected,Ordering::Release);
        plan.push((slot,expected,hook));
    }
    for (i,&(slot,expected,hook)) in plan.iter().enumerate(){
        if !patch_if(slot,expected,hook){
            for &(a,b,c) in plan[..i].iter().rev(){let _=patch_if(a,c,b);}
            log("input lock: patch failed; gate disabled");return;
        }
    }
    HOST.store(main,Ordering::Release);
    log("input lock: verified AMD 4.6.1 host; Win32/XInput gates installed");
}

// SDL may have resolved its function table before the mod was loaded. Search only
// the exact verified host's .data section, then require a unique nearby pair of
// exact SDL export pointers. No heap scans, guessed addresses or code patches.
// If this layout isn't present, future GetProcAddress calls are still intercepted.
unsafe fn find_sdl_pair(base:usize,button:usize,axis:usize)->Option<(usize,usize)>{
    let mut buttons=Vec::new();let mut axes=Vec::new();
    let start=base+DATA_RVA;let end=start+DATA_SIZE;
    let mut pos=start;
    while pos<end {
        let mut mbi=[0usize;6];
        if VirtualQuery(pos as *const c_void,&mut mbi,48)==0{break;}
        let next=mbi[0].checked_add(mbi[3])?.min(end);
        if next<=pos{break;}
        let state=mbi[4] as u32;let protect=(mbi[4]>>32) as u32;
        if state==0x1000&&protect&0x101==0&&matches!(protect&0xff,0x04|0x08){
            let mut at=pos;
            while at<next {
                let len=(next-at).min(1024*1024);
                let mut buf=vec![0u8;len];let mut n=0usize;
                if ReadProcessMemory(GetCurrentProcess(),at as *const c_void,buf.as_mut_ptr().cast(),len,&mut n)!=0&&n==len {
                    for (i,chunk) in buf.chunks_exact(8).enumerate(){
                        let v=usize::from_le_bytes(chunk.try_into().unwrap());
                        if v==button{buttons.push(at+i*8);}
                        if v==axis{axes.push(at+i*8);}
                        if buttons.len()>8||axes.len()>8{return None;}
                    }
                }
                at+=len;
            }
        }
        pos=next;
    }
    if buttons.len()!=1||axes.len()!=1{return None;}
    let pair=(buttons[0],axes[0]);
    (pair.0.abs_diff(pair.1)<=128).then_some(pair)
}
pub fn poll_sdl(){
    static POLL:OnceLock<Mutex<(Instant,u8)>>=OnceLock::new();
    let base=HOST.load(Ordering::Acquire);
    if base==0{return;}
    if SDL_BUTTON_HOOKED.load(Ordering::Acquire)&&SDL_AXIS_HOOKED.load(Ordering::Acquire){
        if !SDL_REPORTED.swap(true,Ordering::AcqRel){log("input lock: SDL3 button/axis hooks available");}
        return;
    }
    if active(){return;}
    let Ok(mut state)=POLL.get_or_init(||Mutex::new((Instant::now(),0))).lock() else{return;};
    if state.1>=3||state.0.elapsed()<Duration::from_secs(5){return;}
    state.0=Instant::now();state.1+=1;
    unsafe {
        let sdl=GetModuleHandleW(wide("SDL3.dll").as_ptr());
        if !sdl.is_null(){
            let b=GetProcAddress(sdl,b"SDL_GetGamepadButton\0".as_ptr()) as usize;
            let a=GetProcAddress(sdl,b"SDL_GetGamepadAxis\0".as_ptr()) as usize;
            if b!=0&&a!=0 {
                if let Some((bs,aslot))=find_sdl_pair(base,b,a){
                    SDL_BUTTON.store(b,Ordering::Release);SDL_AXIS.store(a,Ordering::Release);
                    let bh=sdl_button as *const () as usize;let ah=sdl_axis as *const () as usize;
                    if patch_if(bs,b,bh){
                        if patch_if(aslot,a,ah){SDL_BUTTON_HOOKED.store(true,Ordering::Release);SDL_AXIS_HOOKED.store(true,Ordering::Release);log("input lock: SDL3 button/axis table verified and gated");return;}
                        let _=patch_if(bs,bh,b);
                    }
                }
            }
        }
    }
    if state.1==3 {log("input lock: SDL3 table not verified; controller lock may be incomplete on SDL paths");}
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn raw_key_make_becomes_release(){let mut r=[0u8;40];r[0]=1;r[4]=40;r[30]=0x57;r[32]=0x00;r[33]=1;filter_raw(&mut r,false);assert_eq!(r[26],1);assert_eq!(r[32],1);}
    #[test] fn raw_escape_bypass(){let mut r=[0u8;40];r[0]=1;r[4]=40;r[30]=0x1b;let before=r;filter_raw(&mut r,true);assert_eq!(r,before);}
    #[test] fn raw_mouse_neutral_and_release(){let mut r=[0u8;48];r[4]=48;r[28]=1;r[30]=32;r[36]=20;r[40]=10;filter_raw(&mut r,false);assert_eq!(r[28],2);assert!(r[30..44].iter().all(|v|*v==0));}
    #[test] fn malformed_packet_untouched(){let mut r=[0u8;24];r[4]=48;let before=r;filter_raw(&mut r,false);assert_eq!(r,before);}
}
