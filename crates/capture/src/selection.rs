//! Visible, native layered selection window. Physical screen coordinates.
use super::*;
use std::{
    cell::RefCell,
    sync::mpsc::{Receiver, sync_channel},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[derive(Clone, Copy)]
enum Drag {
    New,
    Move,
    Resize,
}
struct State {
    origin: (i32, i32),
    size: (i32, i32),
    rect: Option<Region>,
    before: Option<Region>,
    start: Option<(i32, i32)>,
    drag: Drag,
    accepted: bool,
}
thread_local! { static STATE:RefCell<Option<State>>=const{RefCell::new(None)}; }

pub fn select_region(previous: Option<Region>) -> Receiver<Result<Option<Region>, Error>> {
    let (tx, rx) = sync_channel(1);
    let result = std::thread::Builder::new()
        .name("region-selector".into())
        .spawn(move || {
            let _ = tx.send(run(previous));
        });
    if let Err(e) = result {
        // Disconnected receiver reports failure without blocking the UI.
        eprintln!("Cannot start selection: {e}");
    }
    rx
}
fn run(previous: Option<Region>) -> Result<Option<Region>, Error> {
    let previous = previous
        .filter(|r| super::monitors().is_ok_and(|ms| super::validate_region(r, &ms).is_ok()));
    unsafe {
        // Per-thread context avoids changing eframe's process-wide DPI mode.
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                origin: (x, y),
                size: (width, height),
                rect: previous,
                before: None,
                start: None,
                drag: Drag::New,
                accepted: false,
            })
        });
        let h = GetModuleHandleW(None)?;
        let cls = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: h.into(),
            lpszClassName: w!("KnightRegionSelector"),
            hCursor: LoadCursorW(None, IDC_CROSS)?,
            ..Default::default()
        };
        RegisterClassW(&cls);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_APPWINDOW,
            w!("KnightRegionSelector"),
            w!("Knight — drag around the chessboard; Esc cancels"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(h.into()),
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 100, LWA_ALPHA)?;
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        loop {
            let code = GetMessageW(&mut msg, None, 0, 0).0;
            if code == 0 {
                break;
            }
            if code == -1 {
                return Err(windows::core::Error::from_thread().into());
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetThreadDpiAwarenessContext(old);
        Ok(STATE.with(|s| {
            s.borrow_mut()
                .take()
                .and_then(|v| if v.accepted { v.rect } else { None })
        }))
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: all handles and drawing resources belong to this window's thread.
    unsafe {
        match msg {
            WM_KEYDOWN if wp.0 == 27 => {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_KEYDOWN if wp.0 == 13 => {
                STATE.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        s.accepted = s
                            .rect
                            .as_ref()
                            .is_some_and(|r| r.width >= 16 && r.height >= 16);
                    }
                });
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                STATE.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        s.start = Some((pt.x, pt.y));
                        s.before = s.rect.clone();
                        s.drag = Drag::New;
                        if let Some(r) = &s.rect {
                            let right = r.x + r.width as i32;
                            let bottom = r.y + r.height as i32;
                            if (pt.x - right).abs() < 18 && (pt.y - bottom).abs() < 18 {
                                s.drag = Drag::Resize;
                            } else if pt.x >= r.x && pt.x < right && pt.y >= r.y && pt.y < bottom {
                                s.drag = Drag::Move;
                            }
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                STATE.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut()
                        && let Some((sx, sy)) = s.start
                    {
                        let x = pt.x.clamp(s.origin.0, s.origin.0 + s.size.0);
                        let y = pt.y.clamp(s.origin.1, s.origin.1 + s.size.1);
                        s.rect = Some(match (s.drag, &s.before) {
                            (Drag::Move, Some(r)) => Region {
                                x: (r.x + x - sx)
                                    .clamp(s.origin.0, s.origin.0 + s.size.0 - r.width as i32),
                                y: (r.y + y - sy)
                                    .clamp(s.origin.1, s.origin.1 + s.size.1 - r.height as i32),
                                ..r.clone()
                            },
                            (Drag::Resize, Some(r)) => Region {
                                width: (x - r.x).max(16) as u32,
                                height: (y - r.y).max(16) as u32,
                                ..r.clone()
                            },
                            _ => Region {
                                x: sx.min(x),
                                y: sy.min(y),
                                width: sx.abs_diff(x),
                                height: sy.abs_diff(y),
                            },
                        });
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let accepted = STATE.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        s.accepted = s.start.take().is_some()
                            && s.rect
                                .as_ref()
                                .is_some_and(|r| r.width >= 128 && r.height >= 128);
                        s.accepted
                    } else {
                        false
                    }
                });
                if accepted {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut bounds = RECT::default();
                let _ = GetClientRect(hwnd, &mut bounds);
                let bg = CreateSolidBrush(COLORREF(0x00201810));
                FillRect(dc, &bounds, bg);
                let _ = DeleteObject(bg.into());
                STATE.with(|s| {
                    if let Some(s) = s.borrow().as_ref()
                        && let Some(r) = &s.rect
                    {
                        let l = r.x - s.origin.0;
                        let t = r.y - s.origin.1;
                        let right = l + r.width as i32;
                        let bottom = t + r.height as i32;
                        let brush = CreateSolidBrush(COLORREF(0x00C9DF65));
                        for strip in [
                            RECT {
                                left: l,
                                top: t,
                                right,
                                bottom: t + 4,
                            },
                            RECT {
                                left: l,
                                top: bottom - 4,
                                right,
                                bottom,
                            },
                            RECT {
                                left: l,
                                top: t,
                                right: l + 4,
                                bottom,
                            },
                            RECT {
                                left: right - 4,
                                top: t,
                                right,
                                bottom,
                            },
                        ] {
                            FillRect(dc, &strip, brush);
                        }
                        let _ = DeleteObject(brush.into());
                    }
                });
                SetTextColor(dc, COLORREF(0x00FFFFFF));
                SetBkMode(dc, TRANSPARENT);
                let mut label:Vec<u16>="KNIGHT: Drag from one board corner to the opposite corner. Release to start. Esc cancels.".encode_utf16().collect();
                let mut text = RECT {
                    left: 30,
                    top: 30,
                    right: bounds.right - 30,
                    bottom: 100,
                };
                DrawTextW(dc, &mut label, &mut text, DT_LEFT | DT_WORDBREAK);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}
