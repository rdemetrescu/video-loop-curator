//! Registro da abertura e erros que fecham o app.
//!
//! No Windows, com dois cliques, o app não tem terminal: um erro na abertura
//! fechava o app calado. Agora cada etapa da abertura vai para o
//! `abertura.log` da pasta de configuração, e um erro que fecha o app (ou um
//! travamento) aparece numa janela, com o caminho do registro.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

/// Nome do registro, na pasta de configuração (refeito a cada abertura).
const LOG_FILE: &str = "abertura.log";

static LOG: Mutex<Option<(std::fs::File, Instant)>> = Mutex::new(None);

fn log_path() -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join(LOG_FILE))
}

/// Começa o registro e passa a mostrar os erros que fecham o app. Chamar
/// depois de renomear a pasta de configuração antiga (criar a nova antes
/// impediria a troca).
pub fn start() {
    if let Some(path) = log_path() {
        let file = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::File::create(&path));
        if let Ok(file) = file {
            *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some((file, Instant::now()));
        }
    }
    step(&format!(
        "{} ({} {})",
        crate::view::app_version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    if let Ok(exe) = std::env::current_exe() {
        step(&format!("programa: {}", exe.display()));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        step(&format!("argumentos: {:?}", args));
    }

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        let msg = format!("Erro interno: {}", info);
        step(&msg);
        step(&format!(
            "rastro:\n{}",
            std::backtrace::Backtrace::force_capture()
        ));
        show_error(&msg);
    }));
    #[cfg(windows)]
    windows::catch_crashes();
}

/// Anota uma etapa da abertura (com o tempo desde o começo).
pub fn step(text: &str) {
    // try_lock: um travamento no meio de uma anotação não pode travar a outra
    let Ok(mut guard) = LOG.try_lock() else {
        return;
    };
    if let Some((file, t0)) = guard.as_mut() {
        let _ = writeln!(file, "[{:>6} ms] {}", t0.elapsed().as_millis(), text);
        let _ = file.flush();
    }
}

/// Anota o primeiro quadro desenhado (o fim da abertura); depois, nada.
pub fn first_frame() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| step("primeiro quadro desenhado: app aberto"));
}

/// Erro que impede o app de abrir: anota, avisa (terminal e janela) e sai.
pub fn fatal(text: &str) -> ! {
    step(text);
    eprintln!("{}", text);
    show_error(text);
    std::process::exit(1);
}

/// Mostra o erro numa janela do sistema (no Windows; nos outros, o terminal
/// já mostrou).
fn show_error(text: &str) {
    let where_ = log_path().map_or(String::new(), |p| {
        format!("\n\nO registro da abertura está em:\n{}", p.display())
    });
    let body = format!(
        "O Curador de Vídeos em Loop encontrou um erro:\n\n{}{}",
        text, where_
    );
    #[cfg(windows)]
    windows::message_box(&body);
    #[cfg(not(windows))]
    let _ = body;
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SetUnhandledExceptionFilter, EXCEPTION_POINTERS,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn message_box(text: &str) {
        let text = wide(text);
        let title = wide(crate::view::app_version());
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    /// O arquivo (o .exe ou uma DLL, como a do driver de vídeo) em que fica
    /// o endereço.
    fn module_of(addr: *const core::ffi::c_void) -> Option<String> {
        let mut module: HMODULE = std::ptr::null_mut();
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let mut name = [0u16; 512];
        unsafe {
            if GetModuleHandleExW(flags, addr as *const u16, &mut module) == 0 {
                return None;
            }
            let len = GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32);
            (len > 0).then(|| String::from_utf16_lossy(&name[..len as usize]))
        }
    }

    unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
        let record = unsafe { (*info).ExceptionRecord.as_ref() };
        let msg = match record {
            Some(r) => format!(
                "O app travou: exceção 0x{:08X} em {}",
                r.ExceptionCode as u32,
                module_of(r.ExceptionAddress).unwrap_or_else(|| "lugar desconhecido".into())
            ),
            None => "O app travou (sem detalhes da exceção)".to_string(),
        };
        super::step(&msg);
        super::show_error(&msg);
        // EXCEPTION_CONTINUE_SEARCH: o Windows segue como antes (fecha o app)
        0
    }

    /// Um travamento (acesso inválido à memória, numa DLL ou no driver)
    /// fechava o app sem nada: agora é anotado e avisado.
    pub fn catch_crashes() {
        unsafe {
            SetUnhandledExceptionFilter(Some(on_crash));
        }
    }
}
