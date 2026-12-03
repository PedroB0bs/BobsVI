//! `bobsvi setup`: scripts\setup-pc.ps1 in Rust. Checks this PC for what the Direct3D 12 runtime (d3d12\) needs
//! to build and run, and installs what is missing, asking before each piece:
//!
//! - Visual Studio 2022 Build Tools with the C++ workload, and Rust, through winget (Microsoft's and the Rust
//!   project's own packages), and the Rust version d3d12\rust-toolchain.toml pins, through rustup;
//! - NVIDIA's DLSS files ([`crate::dlss`]), Microsoft's newer Direct3D 12 on Windows 10 ([`crate::d3d12`]) and
//!   the runtime itself ([`crate::runtime_build`]);
//! - Windows' management of the page file, in an elevated copy of this program.
//!
//! `--check-only` reports and installs nothing; `--yes` installs every missing piece unasked. Without a console
//! to answer in (the launcher's log box, a pipe) nothing is asked and nothing installed. Of the game, only the
//! sizes of the files game\xbox-1.0.2.1.json lists are read. Messages are in Portuguese when Windows is, else
//! in English; BOBSVI_LANG=en (or pt) picks one. The exit code is the number of pieces still missing.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::console::{self, Color};
use crate::json::{self, Value};
use crate::{args, d3d12, dlss, runtime_build, system, tools};

/// The option that makes this the elevated helper that lets Windows manage the page file.
const SET_PAGEFILE: &str = "--set-managed-pagefile";

/// winget's "already installed, no newer version" (0x8A15002B).
const WINGET_ALREADY_INSTALLED: i32 = 0x8A15_002B_u32 as i32;

/// Programs that keep gigabytes of RAM while the game runs.
const HEAVY: [&str; 9] = [
    "Discord",
    "opera",
    "opera_gx",
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "Spotify",
    "steamwebhelper",
];

const GB: f64 = (1u64 << 30) as f64;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ok,
    Missing,
    Warn,
    Info,
}

pub(crate) fn run(args: &[String]) -> i32 {
    if args.len() == 1 && args[0] == SET_PAGEFILE {
        return match system::set_automatic_pagefile() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }
    let options = match args::parse(args, &["checkonly", "yes", "nobuild", "nodlss"], &["game"]) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("bobsvi setup: {e}");
            return 2;
        }
    };
    let repo = match crate::repo_root() {
        Ok(repo) => repo,
        Err(e) => {
            console::line(&format!("{e:#}"), Some(Color::Red));
            return 1;
        }
    };
    let pt = match std::env::var("BOBSVI_LANG").ok().filter(|l| !l.is_empty()) {
        Some(lang) => lang.to_ascii_lowercase().starts_with("pt"),
        None => system::ui_is_portuguese(),
    };
    let runtime = repo.join("d3d12");
    let mut setup = Setup {
        check_only: options.switch("checkonly"),
        yes: options.switch("yes"),
        no_build: options.switch("nobuild"),
        no_dlss: options.switch("nodlss"),
        game: options.value("game").unwrap_or_default().to_string(),
        pt,
        interactive: console::interactive(),
        missing: Vec::new(),
        path: std::env::var_os("PATH").unwrap_or_default(),
        runtime_exe: runtime.join(r"target\diag\bobsvi-runtime.exe"),
        prebuilt: prebuilt(&repo, &runtime),
        dlss_lib: runtime.join(r"nvidia-sdk\DLSS\lib\Windows_x86_64\x64\nvsdk_ngx_d.lib"),
        agility: runtime.join(r"target\diag\D3D12\D3D12Core.dll"),
        repo,
        runtime,
    };
    setup.check()
}

struct Setup {
    check_only: bool,
    yes: bool,
    no_build: bool,
    no_dlss: bool,
    game: String,
    /// Messages in Portuguese.
    pt: bool,
    /// There is a console to answer questions in.
    interactive: bool,
    /// What is reported missing, in order.
    missing: Vec<String>,
    /// PATH for the tools run, with what this run found or installed (the script's $env:Path).
    path: OsString,
    repo: PathBuf,
    runtime: PathBuf,
    runtime_exe: PathBuf,
    /// The play build a release download comes with ([`prebuilt`]): no build tools are needed then.
    prebuilt: Option<PathBuf>,
    dlss_lib: PathBuf,
    agility: PathBuf,
}

/// The release download's runtime: `target\play\bobsvi-runtime.exe` where the checkout's root has `PREBUILT.txt`,
/// which only the release workflow writes (.github/workflows/release.yml); a clone has none.
fn prebuilt(repo: &Path, runtime: &Path) -> Option<PathBuf> {
    let exe = runtime.join(r"target\play\bobsvi-runtime.exe");
    (repo.join("PREBUILT.txt").is_file() && exe.is_file()).then_some(exe)
}

impl Setup {
    /// The message in this run's language.
    fn t(&self, en: impl Into<String>, pt: impl Into<String>) -> String {
        if self.pt { pt.into() } else { en.into() }
    }

    fn report(&mut self, state: State, what: &str, note: &str) {
        let (tag, color) = match state {
            State::Ok => ("   OK  ".to_string(), Color::Green),
            State::Missing => (self.t("MISSING", " FALTA "), Color::Red),
            State::Warn => (self.t("  NOTE ", " AVISO "), Color::Yellow),
            State::Info => ("  INFO ".to_string(), Color::Cyan),
        };
        console::write(&format!("[{tag}] "), Some(color));
        console::line(what, None);
        if !note.is_empty() {
            for line in note.split('\n') {
                console::line(&format!("          {line}"), Some(Color::DarkGray));
            }
        }
        if state == State::Missing {
            self.missing.push(what.to_string());
        }
    }

    fn section(&self, title: &str) {
        println!();
        console::line(&format!("== {title} =="), Some(Color::White));
    }

    /// Asks a yes or no question: no under --check-only or without a console (unless --yes), yes under --yes.
    fn ask(&self, question: &str) -> bool {
        if self.check_only || !(self.yes || self.interactive) {
            return false;
        }
        if self.yes {
            return true;
        }
        let choices = self.t("[Y/n]", "[S/n]");
        console::read_answer(&format!("  {question} {choices}"))
            .is_some_and(|a| console::is_yes(&a))
    }

    fn which(&self, name: &str) -> Option<PathBuf> {
        tools::which(name, &self.path)
    }

    /// Runs a tool in this window; its exit code (None where it did not start).
    fn run_tool(&self, program: &Path, args: &[&str]) -> Option<i32> {
        match Command::new(program)
            .args(args)
            .env("PATH", &self.path)
            .status()
        {
            Ok(status) => Some(status.code().unwrap_or(1)),
            Err(e) => {
                println!("  {} did not start: {e}", program.display());
                None
            }
        }
    }

    /// `winget install` of `id` with its agreements accepted (the user said yes to this piece): whether it
    /// installed, or was there already.
    fn install_winget(&self, id: &str, extra: &[&str]) -> bool {
        let Some(winget) = self.which("winget") else {
            return false;
        };
        let mut args = vec![
            "install",
            "--id",
            id,
            "--exact",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ];
        args.extend_from_slice(extra);
        matches!(
            self.run_tool(&winget, &args),
            Some(0 | WINGET_ALREADY_INSTALLED)
        )
    }

    /// Runs one of the fetch steps: its failure is shown and this run goes on; what is on disk afterwards
    /// decides what is reported.
    fn step(&self, result: anyhow::Result<()>) {
        if let Err(e) = result {
            console::line(&format!("  {e:#}"), Some(Color::Red));
        }
    }

    fn find_cargo(&mut self) -> bool {
        tools::find_cargo(&mut self.path).is_some()
    }

    fn check(&mut self) -> i32 {
        let has_winget = self.which("winget").is_some();
        console::line(
            &self.t(
                "BobsVI: checking this PC for the Direct3D 12 runtime",
                "BobsVI: conferindo este PC para o runtime Direct3D 12",
            ),
            None,
        );
        if self.check_only {
            console::line(
                &self.t(
                    "(check only: nothing is installed)",
                    "(so conferindo: nada sera instalado)",
                ),
                None,
            );
        }
        let windows10 = self.this_pc();
        let (nvidia_rtx, fsr_candidate) = self.graphics_card();
        if self.prebuilt.is_some() {
            self.section(&self.t("To build the runtime", "Para compilar o runtime"));
            let what = self.t("Visual Studio C++ build tools and Rust", "Ferramentas C++ do Visual Studio e Rust");
            let note = self.t(
                "Not needed: this download comes built (PREBUILT.txt). Only to build it yourself, with DLSS for example.",
                "Nao precisa: este download ja vem compilado (PREBUILT.txt). So para compilar voce mesmo, com DLSS por exemplo.",
            );
            self.report(State::Info, &what, &note);
        } else {
            self.build_tools(has_winget);
        }
        self.runtime_files(nvidia_rtx, fsr_candidate, windows10);
        self.your_copy();
        self.summary()
    }

    /// Windows, the processor, memory, the page file, programs running and the disks. Whether this is Windows
    /// 10.
    fn this_pc(&mut self) -> bool {
        self.section(&self.t("This PC", "Este PC"));
        let build = system::windows_build();
        let windows10 = build < 22000;
        if !system::is_64bit_windows() {
            let what = self.t("A 64-bit Windows", "Windows de 64 bits");
            let note = self.t("The runtime is x64 only.", "O runtime so roda em x64.");
            self.report(State::Missing, &what, &note);
        } else if build < 18363 {
            let note = self.t(
                "Microsoft's newer Direct3D 12 needs Windows 10 1909 or later: update Windows.",
                "O Direct3D 12 novo da Microsoft precisa do Windows 10 1909 ou mais novo: atualize o Windows.",
            );
            self.report(
                State::Missing,
                &format!("Windows 10 1909+ (build {build})"),
                &note,
            );
        } else {
            let name = if windows10 {
                "Windows 10"
            } else {
                "Windows 11"
            };
            self.report(State::Ok, &format!("{name} (build {build}), 64-bit"), "");
        }

        let avx = system::processor_feature(39);
        let avx2 = system::processor_feature(40);
        let cpu_name = collapse_spaces(&system::cpu_name());
        let threads = system::logical_processors();
        if avx2 {
            self.report(
                State::Ok,
                &format!("{cpu_name} ({threads} threads), AVX2"),
                "",
            );
        } else if avx {
            let note = self.t(
                "The game's code needs AVX2 (Intel Haswell / AMD Zen or newer); this CPU has only AVX.",
                "O codigo do jogo precisa de AVX2 (Intel Haswell / AMD Zen ou mais novo); este processador so tem AVX.",
            );
            self.report(State::Missing, &format!("{cpu_name} (AVX2)"), &note);
        } else {
            let note = self.t(
                "Windows did not say whether this CPU has AVX2, which the game's code needs.",
                "O Windows nao informou se este processador tem AVX2, que o codigo do jogo precisa.",
            );
            self.report(State::Warn, &cpu_name, &note);
        }
        if system::cpu_vendor().eq_ignore_ascii_case("GenuineIntel") {
            let what = self.t("Intel CPU: works", "Processador Intel: funciona");
            let note = self.t(
                "The game uses four AMD-only instructions; the runtime steps over them on Intel.",
                "O jogo usa quatro instrucoes so de AMD; o runtime contorna elas em processadores Intel.",
            );
            self.report(State::Info, &what, &note);
        }
        let what = self.t(
            "One CPU thread limits the frame rate as much as the graphics card",
            "Uma UNICA thread do processador limita o FPS tanto quanto a placa de video",
        );
        let note = self.t(
            "It is the thread that hands the game's work to the card. The README's numbers come from a Ryzen 5 7600X;\n\
             slower cores give fewer frames, and more cores do not make up for it.",
            "E a thread que entrega o trabalho do jogo para a placa. Os numeros do README vem de um Ryzen 5 7600X;\n\
             nucleos mais lentos dao menos quadros, e mais nucleos nao compensam.",
        );
        self.report(State::Info, &what, &note);

        let (ram, commit) = system::memory();
        let ram_gb = whole_gb(ram);
        if ram_gb < 16 {
            let note = self.t(
                "The measured machines have 32 GB; with less than 16 GB the game may run out of memory.",
                "As maquinas medidas tem 32 GB; com menos de 16 GB o jogo pode ficar sem memoria.",
            );
            self.report(State::Warn, &format!("{ram_gb} GB RAM"), &note);
        } else {
            self.report(State::Ok, &format!("{ram_gb} GB RAM"), "");
        }

        // The runtime's own process holds 40 to 46 GB of private memory in long sessions, more than a 32 GB PC
        // has: the rest must fit in the page file, or Windows refuses the next allocation and the game stops.
        // RAM plus page file is the commit limit; 64 GB leaves room for Windows and the rest.
        let commit_gb = whole_gb(commit);
        if system::automatic_pagefile() {
            let what = self.t(
                format!("Page file managed by Windows ({commit_gb} GB with the RAM now; it grows when needed)"),
                format!("Arquivo de paginacao gerenciado pelo Windows ({commit_gb} GB junto com a RAM agora; cresce quando precisa)"),
            );
            self.report(State::Ok, &what, "");
        } else if commit_gb < 64 {
            let what = self.t(
                format!("RAM + page file: {commit_gb} GB, a fixed size"),
                format!("RAM + arquivo de paginacao: {commit_gb} GB, tamanho fixo"),
            );
            let note = self.t(
                "The game's process reaches 40 to 46 GB in long sessions; past the limit Windows refuses memory and the game\n\
                 stops. Let Windows manage the page file (it then grows when needed; it takes effect after a restart).",
                "O processo do jogo chega a 40-46 GB em sessoes longas; passando do limite, o Windows nega memoria e o jogo\n\
                 para. Deixe o Windows gerenciar o arquivo de paginacao (ai ele cresce quando precisa; vale depois de reiniciar).",
            );
            self.report(State::Warn, &what, &note);
            let question = self.t(
                "Let Windows manage the page file now (asks for administrator rights; restart afterwards)?",
                "Deixar o Windows gerenciar o arquivo de paginacao agora (pede permissao de administrador; reinicie depois)?",
            );
            if self.ask(&question) {
                self.manage_pagefile();
            }
        } else {
            let what = self.t(
                format!("RAM + page file: {commit_gb} GB"),
                format!("RAM + arquivo de paginacao: {commit_gb} GB"),
            );
            self.report(State::Ok, &what, "");
        }

        let heavy = heavy_programs(&system::processes());
        if !heavy.is_empty() {
            let list = heavy
                .iter()
                .map(|(name, gb)| format!("{name} {} GB", console::n1(*gb)))
                .collect::<Vec<_>>()
                .join(", ");
            let what = self.t(
                format!("Close before playing: {list}"),
                format!("Feche antes de jogar: {list}"),
            );
            let note = self.t(
                "Every gigabyte they hold is one the game takes from the disk instead.",
                "Cada gigabyte que eles seguram e um que o jogo vai buscar no disco.",
            );
            self.report(State::Info, &what, &note);
        }
        if system::runs_as_administrator() {
            let what = self.t(
                "This window runs as administrator",
                "Esta janela esta rodando como administrador",
            );
            let note = self.t(
                "Open the launcher with a plain double-click: NVIDIA's driver keeps an administrator's shader cache in\n\
                 another folder, and the game then compiles its shaders again while it runs.",
                "Abra o launcher com dois cliques normais: o driver da NVIDIA guarda o cache de shaders do administrador\n\
                 em outra pasta, e o jogo recompila os shaders enquanto roda.",
            );
            self.report(State::Warn, &what, &note);
        }

        let local_app_data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
        for drive in drives(&[&self.repo, &local_app_data]) {
            let free = whole_gb(system::free_bytes(Path::new(&format!("{drive}\\"))).unwrap_or(0));
            let what = format!("{drive} {free} GB {}", self.t("free", "livres"));
            if free < 20 {
                let note = self.t(
                    "The build tools, the build and the shader caches take 15 to 20 GB together.",
                    "As ferramentas de compilacao, o build e os caches de shader ocupam de 15 a 20 GB juntos.",
                );
                self.report(State::Warn, &what, &note);
            } else {
                self.report(State::Ok, &what, "");
            }
        }
        windows10
    }

    /// The elevated helper: this program again with [`SET_PAGEFILE`], as the script ran an elevated PowerShell.
    fn manage_pagefile(&mut self) {
        let result = std::env::current_exe()
            .and_then(|exe| system::run_elevated_hidden(&exe, &format!("setup {SET_PAGEFILE}")));
        match result {
            Ok(0) if system::automatic_pagefile() => {
                let what = self.t(
                    "Page file: managed by Windows from the next restart",
                    "Arquivo de paginacao: gerenciado pelo Windows a partir da proxima reinicializacao",
                );
                self.report(State::Ok, &what, "");
            }
            Ok(_) => {
                let what = self.t(
                    "The page file was not changed",
                    "O arquivo de paginacao nao foi alterado",
                );
                self.report(State::Warn, &what, "");
            }
            Err(_) => {
                let what = self.t(
                    "The page file was not changed (administrator rights refused)",
                    "O arquivo de paginacao nao foi alterado (permissao de administrador negada)",
                );
                self.report(State::Warn, &what, "");
            }
        }
    }

    /// The NVIDIA, AMD and Intel display adapters. Whether one is an NVIDIA RTX, and whether one is a card for
    /// AMD's FSR 3 frame generation (RTX 20 and 30, Radeon RX 6000 and newer).
    fn graphics_card(&mut self) -> (bool, bool) {
        self.section(&self.t("Graphics card", "Placa de video"));
        let gpus: Vec<_> = system::display_devices()
            .into_iter()
            .filter(|g| known_vendor(&g.pnp_id))
            .collect();
        let (mut nvidia_rtx, mut fsr_candidate) = (false, false);
        for gpu in &gpus {
            let name = gpu.name.trim();
            if contains_ci(name, "Basic Display") || contains_ci(name, "Basic Render") {
                // Without its maker's driver Windows calls every card this: neither its model nor its driver can
                // be told.
                let maker = vendor_name(&gpu.pnp_id);
                let what = self.t(
                    format!("{maker}'s driver for this card"),
                    format!("Driver da {maker} para esta placa"),
                );
                let note = self.t(
                    format!("Windows runs it with its basic display driver: install the {maker} driver, then run this again."),
                    format!("O Windows esta usando o driver basico de video: instale o driver da {maker} e rode isto de novo."),
                );
                self.report(State::Missing, &what, &note);
                continue;
            }
            if contains_ci(&gpu.pnp_id, "VEN_10DE") {
                let driver = nvidia_driver(&gpu.driver_version);
                if contains_ci(name, "RTX") {
                    nvidia_rtx = true;
                    if is_rtx_40_or_50(name) && !contains_ci(name, "Quadro") {
                        let note = self.t(
                            "DLSS and DLSS frame generation.",
                            "DLSS e geracao de quadros do DLSS.",
                        );
                        self.report(State::Ok, &format!("{name} (driver {driver})"), &note);
                    } else {
                        fsr_candidate = true;
                        let note = self.t(
                            "DLSS yes. DLSS frame generation is RTX 40/50 only: AMD's FSR 3 frame generation (-FsrFrameGen)\n\
                             works here with AMD's two DLLs in d3d12\\amd-sdk\\FidelityFX\\bin (d3d12\\README.md).",
                            "DLSS sim. A geracao de quadros do DLSS e so para RTX 40/50: a do FSR 3 da AMD (-FsrFrameGen)\n\
                             funciona aqui com as duas DLLs da AMD em d3d12\\amd-sdk\\FidelityFX\\bin (d3d12\\README.md).",
                        );
                        self.report(State::Ok, &format!("{name} (driver {driver})"), &note);
                    }
                } else if is_gtx_16(name) {
                    let note = self.t(
                        "Mesh shaders yes, DLSS no: the picture is stretched to the screen.",
                        "Mesh shaders sim, DLSS nao: a imagem e esticada para a tela.",
                    );
                    self.report(State::Warn, &format!("{name} (driver {driver})"), &note);
                } else {
                    let note = self.t(
                        "Needs shader model 6.6 and mesh shaders: an NVIDIA RTX 20 or newer (or GTX 16).",
                        "Precisa de shader model 6.6 e mesh shaders: uma NVIDIA RTX 20 ou mais nova (ou GTX 16).",
                    );
                    self.report(State::Missing, name, &note);
                }
            } else if contains_ci(&gpu.pnp_id, "VEN_1002") {
                if is_rx_6_7_9(name) {
                    fsr_candidate = true;
                    let note = self.t(
                        "Measured on a Radeon RX 6800 (README).",
                        "Medido numa Radeon RX 6800 (README).",
                    );
                    self.report(
                        State::Ok,
                        &format!("{name} (driver {})", gpu.driver_version),
                        &note,
                    );
                } else {
                    let note = self.t(
                        "Needs shader model 6.6 and mesh shaders: an AMD RX 6000 (RDNA 2) or newer.",
                        "Precisa de shader model 6.6 e mesh shaders: uma AMD RX 6000 (RDNA 2) ou mais nova.",
                    );
                    self.report(State::Warn, name, &note);
                }
            } else {
                let note = self.t(
                    "Intel graphics are not measured; an integrated chip is far too slow for the game.",
                    "Placas Intel nao foram medidas; um chip integrado e lento demais para o jogo.",
                );
                self.report(State::Warn, name, &note);
            }
        }
        if gpus.is_empty() {
            let what = self.t(
                "A Direct3D 12 graphics card",
                "Uma placa de video Direct3D 12",
            );
            let note = self.t(
                "Windows lists no NVIDIA, AMD or Intel card.",
                "O Windows nao lista nenhuma placa NVIDIA, AMD ou Intel.",
            );
            self.report(State::Missing, &what, &note);
        } else if gpus.len() > 1 {
            let what = self.t("More than one graphics card", "Mais de uma placa de video");
            let note = self.t(
                "Name the one to play on: Launcher > Settings > Adapter, or -Adapter '3080' (part of its name).\n\
                 Windows' default can be the integrated one, where DLSS cannot start.",
                "Escolha a placa do jogo: Launcher > Settings > Adapter, ou -Adapter '3080' (parte do nome).\n\
                 A placa padrao do Windows pode ser a integrada, onde o DLSS nao inicia.",
            );
            self.report(State::Warn, &what, &note);
        }
        (nvidia_rtx, fsr_candidate)
    }

    /// Visual Studio's C++ build tools and Rust, offered through winget where they are missing.
    fn build_tools(&mut self, has_winget: bool) {
        self.section(&self.t("To build the runtime", "Para compilar o runtime"));
        let mut vc = tools::find_vc_tools();
        let mut sdk = tools::find_windows_sdk();
        if let (Some(vc), Some(sdk)) = (&vc, &sdk) {
            let what = self.t(
                "Visual Studio C++ build tools",
                "Ferramentas C++ do Visual Studio",
            );
            self.report(State::Ok, &what, &format!("{vc}; Windows SDK {sdk}"));
        } else {
            let what = self.t(
                "Visual Studio 2022 Build Tools with \"Desktop development with C++\"",
                "Visual Studio 2022 Build Tools com \"Desenvolvimento para desktop com C++\"",
            );
            let question = self.t(
                format!("Install {what} now (about 7 GB, Microsoft's installer asks for administrator rights)?"),
                format!("Instalar {what} agora (cerca de 7 GB; o instalador da Microsoft pede permissao de administrador)?"),
            );
            if has_winget && self.ask(&question) {
                console::line(
                    &self.t(
                        "  Installing: this takes 10 to 30 minutes ...",
                        "  Instalando: leva de 10 a 30 minutos ...",
                    ),
                    None,
                );
                // Its exit code can say "restart needed" after a good install: what is on disk decides.
                self.install_winget(
                    "Microsoft.VisualStudio.2022.BuildTools",
                    &["--override", "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"],
                );
                vc = tools::find_vc_tools();
                sdk = tools::find_windows_sdk();
                if let (Some(vc), Some(sdk)) = (&vc, &sdk) {
                    self.report(State::Ok, &what, &format!("{vc}; Windows SDK {sdk}"));
                } else {
                    let note = self.t(
                        "The install did not finish. If Visual Studio is already here, open the Visual Studio Installer, Modify, and tick \"Desktop development with C++\".",
                        "A instalacao nao terminou. Se o Visual Studio ja esta instalado, abra o Visual Studio Installer, Modificar, e marque \"Desenvolvimento para desktop com C++\".",
                    );
                    self.report(State::Missing, &what, &note);
                }
            } else {
                let note = self.t(
                    "https://visualstudio.microsoft.com/visual-cpp-build-tools/ : tick \"Desktop development with C++\".",
                    "https://visualstudio.microsoft.com/visual-cpp-build-tools/ : marque \"Desenvolvimento para desktop com C++\".",
                );
                self.report(State::Missing, &what, &note);
            }
        }

        let toolchain = std::fs::read_to_string(self.runtime.join("rust-toolchain.toml"))
            .ok()
            .and_then(|text| tools::pinned_channel(&text))
            .unwrap_or_default();
        let mut has_cargo = self.find_cargo();
        if !has_cargo
            && has_winget
            && self.ask(&self.t(
                "Install Rust (rustup, from the Rust project) now?",
                "Instalar o Rust (rustup, do projeto Rust) agora?",
            ))
        {
            if self.install_winget("Rustlang.Rustup", &[]) {
                // PATH as Windows now has it: the install does not reach this window's copy by itself.
                self.path = system::registry_path();
            }
            has_cargo = self.find_cargo();
        }
        let rustup = self.which("rustup");
        match (has_cargo, rustup) {
            (true, None) => {
                // A cargo without rustup (Rust's own installer, a package manager) cannot take the pinned version
                // by itself.
                let note = self.t(
                    format!(
                        "cargo is here without rustup: the build wants Rust {toolchain} (d3d12\\rust-toolchain.toml).\n\
                         If the build fails, install Rust through https://rustup.rs/ instead."
                    ),
                    format!(
                        "O cargo esta instalado sem o rustup: o build quer o Rust {toolchain} (d3d12\\rust-toolchain.toml).\n\
                         Se o build falhar, instale o Rust pelo https://rustup.rs/."
                    ),
                );
                self.report(State::Warn, &format!("Rust {toolchain}"), &note);
            }
            (true, Some(rustup)) => {
                let installed = Command::new(&rustup)
                    .args(["toolchain", "list"])
                    .env("PATH", &self.path)
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default();
                let question = self.t(
                    format!("Install the Rust {toolchain} toolchain the runtime is pinned to (about 300 MB)?"),
                    format!("Instalar o Rust {toolchain}, a versao fixada pelo runtime (cerca de 300 MB)?"),
                );
                if contains_ci(&installed, &toolchain) {
                    self.report(State::Ok, &format!("Rust {toolchain}"), "");
                } else if self.ask(&question) {
                    let mut code = self.run_tool(
                        &rustup,
                        &["toolchain", "install", &toolchain, "--profile", "minimal"],
                    );
                    if code == Some(0) {
                        code = self.run_tool(
                            &rustup,
                            &[
                                "component",
                                "add",
                                "rustfmt",
                                "clippy",
                                "--toolchain",
                                &toolchain,
                            ],
                        );
                    }
                    if code == Some(0) {
                        self.report(State::Ok, &format!("Rust {toolchain}"), "");
                    } else {
                        let note = self.t(
                            "rustup could not install it (see above).",
                            "O rustup nao conseguiu instalar (veja acima).",
                        );
                        self.report(State::Missing, &format!("Rust {toolchain}"), &note);
                    }
                } else {
                    let note = self.t(
                        "Rust is here; the first build fetches this version by itself.",
                        "O Rust esta instalado; o primeiro build baixa esta versao sozinho.",
                    );
                    self.report(State::Warn, &format!("Rust {toolchain}"), &note);
                }
            }
            (false, _) => {
                let note = self.t(
                    "https://rustup.rs/ (then open a new window).",
                    "https://rustup.rs/ (depois abra uma janela nova).",
                );
                self.report(State::Missing, "Rust", &note);
            }
        }

        if !has_winget && !(vc.is_some() && sdk.is_some() && has_cargo) {
            let what = self.t(
                "winget is not here, so nothing could be installed for you",
                "O winget nao esta instalado, entao nada pode ser instalado por voce",
            );
            let note = self.t(
                "Install \"App Installer\" from the Microsoft Store, or install the pieces above from their links.",
                "Instale o \"Instalador de Aplicativo\" da Microsoft Store, ou instale as pecas acima pelos links.",
            );
            self.report(State::Warn, &what, &note);
        }
    }

    /// NVIDIA's DLSS files, AMD's FSR 3 DLLs, the runtime's build and Windows 10's Direct3D 12.
    fn runtime_files(&mut self, nvidia_rtx: bool, fsr_candidate: bool, windows10: bool) {
        self.section(&self.t("Runtime files", "Arquivos do runtime"));
        let dlss_name = self.t("NVIDIA's DLSS files", "Arquivos do DLSS da NVIDIA");
        if nvidia_rtx && self.prebuilt.is_some() {
            // NVIDIA's DLSS SDK is linked into the runtime, and a GPL program cannot be handed out with it inside: the
            // download is built without it, and its files alone would do nothing.
            let note = self.t(
                "Not in this download (NVIDIA's SDK cannot ship inside a GPL program). For DLSS: install Rust and \
                 Visual Studio's C++ tools, then BobsVI.bat get-dlss and BobsVI.bat build --profile play.",
                "Nao vem neste download (o SDK da NVIDIA nao pode ir dentro de um programa GPL). Para ter DLSS: instale \
                 o Rust e as ferramentas C++ do Visual Studio, depois BobsVI.bat get-dlss e BobsVI.bat build --profile play.",
            );
            self.report(State::Info, &dlss_name, &note);
        } else if nvidia_rtx && !self.no_dlss {
            if self.dlss_lib.exists() {
                let sdk = self.runtime.join(r"nvidia-sdk\DLSS");
                self.report(State::Ok, &dlss_name, &sdk.display().to_string());
            } else if self.ask(&self.t(
                "Fetch NVIDIA's DLSS files (about 70 MB, from NVIDIA's GitHub, under NVIDIA's licences)?",
                "Baixar os arquivos do DLSS da NVIDIA (cerca de 70 MB, do GitHub da NVIDIA, sob as licencas da NVIDIA)?",
            )) {
                self.step(dlss::fetch(&dlss::Plan::new(&self.runtime)));
                if self.dlss_lib.exists() {
                    self.report(State::Ok, &dlss_name, "");
                } else {
                    let note = self.t("The download failed (see above).", "O download falhou (veja acima).");
                    self.report(State::Missing, &dlss_name, &note);
                }
            } else {
                let note = self.t(
                    "Without them the game runs, stretched to the screen. d3d12\\Get-NVIDIA-DLSS.cmd fetches them.",
                    "Sem eles o jogo roda, com a imagem esticada. d3d12\\Get-NVIDIA-DLSS.cmd baixa eles.",
                );
                self.report(State::Warn, &dlss_name, &note);
            }
        }

        if fsr_candidate {
            // Optional and never downloaded here: AMD's signed DLLs, which play-nvidia.ps1 -FsrFrameGen looks
            // for there.
            let fsr_dir = self.runtime.join(r"amd-sdk\FidelityFX\bin");
            let dlls = [
                "amd_fidelityfx_loader_dx12.dll",
                "amd_fidelityfx_framegeneration_dx12.dll",
            ];
            let name = self.t(
                "AMD's FSR 3 frame generation DLLs (optional)",
                "DLLs do Frame Gen FSR 3 da AMD (opcional)",
            );
            let dir = fsr_dir.display();
            if dlls.iter().all(|d| fsr_dir.join(d).exists()) {
                let note = format!("{dir}\nLauncher > Settings > Frame generation: FSR 3.");
                self.report(State::Ok, &name, &note);
            } else {
                let note = self.t(
                    format!(
                        "For -FsrFrameGen (twice the frames shown): AMD's signed {}\n\
                         from the FidelityFX SDK's bin folder (AMD's GitHub), into {dir}.",
                        dlls.join(" and ")
                    ),
                    format!(
                        "Para o -FsrFrameGen (o dobro de quadros na tela): as DLLs assinadas da AMD {}\n\
                         da pasta bin do FidelityFX SDK (GitHub da AMD), em {dir}.",
                        dlls.join(" e ")
                    ),
                );
                self.report(State::Info, &name, &note);
            }
        }

        if let Some(play) = self.prebuilt.clone() {
            let what = self.t("The runtime (bobsvi-runtime.exe), as downloaded", "O runtime (bobsvi-runtime.exe), como veio no download");
            self.report(State::Ok, &what, &play.display().to_string());
        } else {
            self.runtime_build_step();
        }
        self.agility_step(windows10);
    }

    /// The runtime's diag build: there, made again with DLSS where its SDK came after, or made now.
    fn runtime_build_step(&mut self) {
        let can_build = tools::find_vc_tools().is_some()
            && tools::find_windows_sdk().is_some()
            && self.find_cargo();
        let built_with = self.runtime.join(r"target\diag\built-with.txt");
        let stale_dlss = self.runtime_exe.exists()
            && self.dlss_lib.exists()
            && !self.no_dlss
            && built_with.exists()
            && !std::fs::read(&built_with)
                .is_ok_and(|b| contains_ci(&String::from_utf8_lossy(&b), "dlss"));
        let runtime_name = self.t("The runtime (bobsvi-runtime.exe)", "O runtime (bobsvi-runtime.exe)");
        let runtime_exe = self.runtime_exe.display().to_string();
        if self.runtime_exe.exists() && !stale_dlss {
            self.report(State::Ok, &runtime_name, &runtime_exe);
        } else if stale_dlss && !can_build {
            // play-nvidia.ps1 runs the build that is here as it is: only DLSS waits for the tools.
            let what = self.t("The runtime (bobsvi-runtime.exe), built without DLSS", "O runtime (bobsvi-runtime.exe), compilado sem DLSS");
            let note = self.t(
                "It runs as it is; building it again with DLSS needs the C++ build tools and Rust above.",
                "Ele roda assim; compilar de novo com DLSS precisa das ferramentas C++ e do Rust acima.",
            );
            self.report(State::Warn, &what, &note);
        } else if self.no_build {
            let note = self.t("Not built (-NoBuild): PLAY builds it the first time.", "Nao compilado (-NoBuild): o PLAY compila na primeira vez.");
            self.report(State::Warn, &runtime_name, &note);
        } else if !can_build {
            let note = self.t(
                "It is built once the C++ build tools and Rust above are here.",
                "Ele e compilado quando as ferramentas C++ e o Rust acima estiverem instalados.",
            );
            self.report(State::Missing, &runtime_name, &note);
        } else if self.ask(&if stale_dlss {
            self.t("Build the runtime again, now with DLSS (a few minutes)?", "Compilar o runtime de novo, agora com DLSS (alguns minutos)?")
        } else {
            self.t(
                "Build the runtime now (10 to 30 minutes the first time; crates come from crates.io)?",
                "Compilar o runtime agora (10 a 30 minutos na primeira vez; as bibliotecas vem do crates.io)?",
            )
        }) {
            let code = runtime_build::build(&self.runtime, self.no_dlss, &self.path);
            if code == 0 && self.runtime_exe.exists() {
                self.report(State::Ok, &runtime_name, &runtime_exe);
            } else {
                let note = self.t("The build failed: the error is above.", "O build falhou: o erro esta acima.");
                self.report(State::Missing, &runtime_name, &note);
            }
        } else {
            let note = self.t("Not built yet: PLAY builds it the first time.", "Ainda nao compilado: o PLAY compila na primeira vez.");
            self.report(State::Warn, &runtime_name, &note);
        }
    }

    /// Windows 10's newer Direct3D 12 (the Agility SDK), fetched where it is missing.
    fn agility_step(&mut self, windows10: bool) {
        if windows10 {
            let name = self.t(
                "Microsoft's newer Direct3D 12 (Windows 10 needs it)",
                "O Direct3D 12 novo da Microsoft (o Windows 10 precisa)",
            );
            let agility = self.agility.display().to_string();
            if self.agility.exists() {
                self.report(State::Ok, &name, &agility);
            } else if self.ask(&self.t(
                "Fetch it (about 22 MB, from nuget.org, checked against Microsoft's signature)?",
                "Baixar agora (cerca de 22 MB, do nuget.org, conferido pela assinatura da Microsoft)?",
            )) {
                self.step(d3d12::fetch(&d3d12::Plan::new(&self.runtime)));
                if self.agility.exists() {
                    self.report(State::Ok, &name, &agility);
                } else {
                    let note = self.t("The download failed (see above).", "O download falhou (veja acima).");
                    self.report(State::Missing, &name, &note);
                }
            } else {
                let note = self.t(
                    "Windows 10's own stops at shader model 6.5 and the game closes within seconds.\n\
                     d3d12\\Get-D3D12.cmd fetches it.",
                    "O do proprio Windows 10 para no shader model 6.5 e o jogo fecha em segundos.\n\
                     d3d12\\Get-D3D12.cmd baixa ele.",
                );
                self.report(State::Missing, &name, &note);
            }
        }
    }

    /// The game folder (--game, or the launcher's setting) against the version manifest's files and sizes.
    fn your_copy(&mut self) {
        self.section(&self.t("Your copy of the game", "Sua copia do jogo"));
        if self.game.is_empty() {
            let settings = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
                .join(r"BobsVI\launcher.json");
            if let Ok(bytes) = std::fs::read(&settings) {
                self.game = game_dir_setting(&String::from_utf8_lossy(&bytes));
            }
        }
        let game = self.game.clone();
        if game.is_empty() {
            let what = self.t(
                "No game folder chosen yet",
                "Nenhuma pasta do jogo escolhida ainda",
            );
            let note = self.t(
                "Launcher.bat > Settings > Game folder: the folder of your own Xbox Series package (1.0.2.1).",
                "Launcher.bat > Settings > Game folder: a pasta do seu pacote de Xbox Series (1.0.2.1).",
            );
            self.report(State::Info, &what, &note);
            return;
        }
        let dir = Path::new(&game);
        if !dir.is_dir() {
            // A folder on a drive that is not there (an unplugged disk) included.
            let what = self.t("The game folder", "A pasta do jogo");
            let note = self.t(
                format!("{game} is not there (an external drive unplugged?)."),
                format!("{game} nao existe (um HD externo desconectado?)."),
            );
            self.report(State::Missing, &what, &note);
            return;
        }
        // As make_game.py's check: every file of the version manifest there, at its size (sizes only, nothing is
        // read).
        let manifest_path = self.repo.join(r"game\xbox-1.0.2.1.json");
        let manifest = match std::fs::read_to_string(&manifest_path)
            .map_err(|e| e.to_string())
            .and_then(|t| Manifest::parse(&t))
        {
            Ok(manifest) => manifest,
            Err(e) => {
                let note = format!("{}: {e}", manifest_path.display());
                self.report(State::Warn, &game, &note);
                return;
            }
        };
        let bad: Vec<&str> = manifest
            .files
            .iter()
            .filter(|(name, size)| {
                !std::fs::metadata(dir.join(name)).is_ok_and(|m| m.is_file() && m.len() == *size)
            })
            .map(|(name, _)| name.as_str())
            .collect();
        let count = manifest.files.len();
        let (exe, version) = (&manifest.expected_exe, &manifest.version);
        if !dir.join(exe).is_file() {
            let what = self.t(
                format!("{exe} in the game folder"),
                format!("{exe} na pasta do jogo"),
            );
            self.report(State::Missing, &what, &game);
        } else if !bad.is_empty() {
            let shown = bad.iter().take(3).copied().collect::<Vec<_>>().join(", ");
            let n = bad.len();
            let note = self.t(
                format!(
                    "{n} of the {count} files of version {version} are missing or of another size ({shown} ...):\n\
                     the runtime supports that version only, complete and unmodified."
                ),
                format!(
                    "{n} dos {count} arquivos da versao {version} faltam ou tem outro tamanho ({shown} ...):\n\
                     o runtime so suporta essa versao, completa e sem modificacoes."
                ),
            );
            self.report(State::Warn, &game, &note);
        } else {
            let what = self.t(
                format!("Your copy: the {count} files of version {version}, at their sizes"),
                format!("Sua copia: os {count} arquivos da versao {version}, nos tamanhos certos"),
            );
            self.report(State::Ok, &what, &game);
        }
    }

    fn summary(&self) -> i32 {
        println!();
        if self.missing.is_empty() {
            console::line(
                &self.t(
                    "Ready. Double-click Launcher.bat and press PLAY.",
                    "Tudo pronto. Abra o Launcher.bat e aperte PLAY.",
                ),
                Some(Color::Green),
            );
        } else {
            let n = self.missing.len();
            console::line(
                &self.t(
                    format!("Still missing ({n}):"),
                    format!("Ainda falta ({n}):"),
                ),
                Some(Color::Red),
            );
            for item in &self.missing {
                println!("  - {item}");
            }
            if self.check_only || !self.interactive {
                console::line(
                    &self.t(
                        "Setup.bat installs them, asking before each one.",
                        "O Setup.bat instala, perguntando antes de cada um.",
                    ),
                    None,
                );
            }
        }
        self.missing.len() as i32
    }
}

/// A size in whole gigabytes, as [math]::Round rounds it (halves to even).
fn whole_gb(bytes: u64) -> u64 {
    (bytes as f64 / GB).round_ties_even() as u64
}

/// Runs of white space as one space, trimmed (the script's -replace '\s+', ' ' and Trim()).
fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_ci(text: &str, part: &str) -> bool {
    text.to_ascii_lowercase()
        .contains(&part.to_ascii_lowercase())
}

/// What follows each place `word` is found in `text`, case ignored.
fn after_each<'a>(text: &'a str, word: &str) -> Vec<&'a str> {
    let lower = text.to_ascii_lowercase();
    // ASCII lower-casing keeps every byte's place, so the places found are places in `text`.
    lower
        .match_indices(&word.to_ascii_lowercase())
        .map(|(at, _)| &text[at + word.len()..])
        .collect()
}

/// `digits` ASCII digits at the start of `text`.
fn starts_with_digits(text: &str, digits: usize) -> bool {
    text.len() >= digits && text.as_bytes()[..digits].iter().all(u8::is_ascii_digit)
}

/// The script's 'RTX\s*(40|50)\d{2}\b'.
fn is_rtx_40_or_50(name: &str) -> bool {
    after_each(name, "rtx").into_iter().any(|rest| {
        let rest = rest.trim_start();
        (rest.starts_with("40") || rest.starts_with("50"))
            && starts_with_digits(rest, 4)
            && rest[4..]
                .chars()
                .next()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
    })
}

/// The script's 'GTX\s*16'.
fn is_gtx_16(name: &str) -> bool {
    after_each(name, "gtx")
        .into_iter()
        .any(|rest| rest.trim_start().starts_with("16"))
}

/// The script's 'RX\s*(6|7|9)\d{3}'.
fn is_rx_6_7_9(name: &str) -> bool {
    after_each(name, "rx").into_iter().any(|rest| {
        let rest = rest.trim_start();
        rest.starts_with(['6', '7', '9']) && starts_with_digits(rest, 4)
    })
}

/// The vendor IDs the script looks at: 'VEN_(10DE|1002|8086)'.
fn known_vendor(pnp_id: &str) -> bool {
    after_each(pnp_id, "ven_").into_iter().any(|rest| {
        let id = rest.get(..4).unwrap_or("").to_ascii_uppercase();
        matches!(id.as_str(), "10DE" | "1002" | "8086")
    })
}

/// The maker by the device's first 'VEN_([0-9A-F]{4})'.
fn vendor_name(pnp_id: &str) -> &'static str {
    let id = after_each(pnp_id, "ven_")
        .into_iter()
        .filter_map(|rest| rest.get(..4))
        .find(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or("")
        .to_ascii_uppercase();
    match id.as_str() {
        "10DE" => "NVIDIA",
        "1002" => "AMD",
        "8086" => "Intel",
        _ => "",
    }
}

/// NVIDIA's driver version as NVIDIA numbers it: Windows' 32.0.15.6614 is 566.14, the last digit of the third
/// part and the fourth part.
fn nvidia_driver(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    match parts.as_slice() {
        [_, _, third, fourth] if !third.is_empty() => {
            let v = format!("{}{:0>4}", &third[third.len() - 1..], fourth);
            match (v.get(..3), v.get(3..)) {
                (Some(a), Some(b)) => format!("{a}.{b}"),
                _ => version.to_string(),
            }
        }
        _ => version.to_string(),
    }
}

/// The programs of [`HEAVY`] holding 0.2 GB or more, by name (case ignored, the first one's spelling kept)
/// with their working sets added up, largest first: Get-Process | Group-Object | Sort-Object.
fn heavy_programs(processes: &[(String, u64)]) -> Vec<(String, f64)> {
    let mut groups: Vec<(String, u64)> = Vec::new();
    for (name, working_set) in processes {
        if !HEAVY.iter().any(|h| h.eq_ignore_ascii_case(name)) {
            continue;
        }
        match groups
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some((_, sum)) => *sum += working_set,
            None => groups.push((name.clone(), *working_set)),
        }
    }
    let mut heavy: Vec<(String, f64)> = groups
        .into_iter()
        .map(|(n, sum)| (n, sum as f64 / GB))
        .filter(|(_, gb)| *gb >= 0.2)
        .collect();
    heavy.sort_by(|a, b| b.1.total_cmp(&a.1));
    heavy
}

/// The drives of `paths` (`C:`), each once (case ignored), in order.
fn drives(paths: &[&Path]) -> Vec<String> {
    let mut drives: Vec<String> = paths
        .iter()
        .filter_map(|p| {
            let s = p.to_str()?;
            (s.len() >= 2 && s.as_bytes()[1] == b':' && s.as_bytes()[0].is_ascii_alphabetic())
                .then(|| s[..2].to_string())
        })
        .collect();
    drives.sort_by_key(|d| d.to_ascii_lowercase());
    drives.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    drives
}

/// The launcher's game folder (`game_dir` in its settings), or "" where there is none.
fn game_dir_setting(text: &str) -> String {
    json::parse(text)
        .ok()
        .and_then(|v| {
            v.get("game_dir")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// game\xbox-1.0.2.1.json: the version, the executable expected, and each file with its size.
#[derive(Debug)]
struct Manifest {
    version: String,
    expected_exe: String,
    files: Vec<(String, u64)>,
}

impl Manifest {
    fn parse(text: &str) -> Result<Self, String> {
        let doc = json::parse(text)?;
        let text_of = |key: &str| {
            doc.get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or(format!("no {key}"))
        };
        let files = match doc.get("files") {
            Some(files @ Value::Object(_)) => files
                .members()
                .iter()
                .map(|(name, entry)| {
                    let size = entry
                        .get("size")
                        .and_then(Value::as_u64)
                        .ok_or(format!("no size for {name}"))?;
                    Ok((name.clone(), size))
                })
                .collect::<Result<Vec<_>, String>>()?,
            _ => return Err("no files".into()),
        };
        Ok(Self {
            version: text_of("version")?,
            expected_exe: text_of("expected_exe")?,
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_release_download_counts_as_built() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, runtime) = (dir.path(), dir.path().join("d3d12"));
        let exe = runtime.join(r"target\play\bobsvi-runtime.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        // A clone that built the play runtime itself: no PREBUILT.txt.
        std::fs::write(&exe, b"").unwrap();
        assert_eq!(prebuilt(repo, &runtime), None);
        std::fs::write(repo.join("PREBUILT.txt"), b"v0\r\n").unwrap();
        assert_eq!(prebuilt(repo, &runtime), Some(exe.clone()));
        // The note without the program it speaks of.
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(prebuilt(repo, &runtime), None);
    }

    #[test]
    fn the_real_manifest() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        let text = std::fs::read_to_string(repo.join(r"game\xbox-1.0.2.1.json")).unwrap();
        let manifest = Manifest::parse(&text).unwrap();
        assert_eq!(manifest.version, "1.0.2.1");
        assert_eq!(manifest.expected_exe, "game_scarlett_master.exe");
        assert_eq!(manifest.files.len(), 108);
        assert_eq!(
            manifest.files[0],
            ("Bink2Scarlett.dll".to_string(), 255_488)
        );
        assert_eq!(
            manifest.files.last().unwrap(),
            &("xbs_splash.png".to_string(), 2_507_194)
        );
        assert!(
            manifest
                .files
                .iter()
                .any(|(n, _)| n == "data/ttdb/graphics/ttdb_graphics.ttpf")
        );
    }

    #[test]
    fn manifests_that_do_not_read() {
        assert!(Manifest::parse("{}").is_err());
        assert!(
            Manifest::parse(r#"{"version": "1", "expected_exe": "a.exe", "files": {"x": {}}}"#)
                .is_err()
        );
        assert!(
            Manifest::parse(r#"{"version": "1", "expected_exe": "a.exe", "files": []}"#).is_err()
        );
        let ok = Manifest::parse(
            r#"{"version": "1", "expected_exe": "a.exe", "files": {"x": {"size": 3}}}"#,
        )
        .unwrap();
        assert_eq!(ok.files, [("x".to_string(), 3)]);
    }

    #[test]
    fn launcher_settings() {
        let text =
            "{\n  \"game_dir\": \"C:\\\\Users\\\\x\\\\Downloads\\\\Game\",\n  \"dlss\": true\n}";
        assert_eq!(game_dir_setting(text), r"C:\Users\x\Downloads\Game");
        assert_eq!(game_dir_setting("{\"game_dir\": null}"), "");
        assert_eq!(game_dir_setting("{}"), "");
        assert_eq!(game_dir_setting("not json"), "");
    }

    #[test]
    fn nvidia_driver_versions() {
        assert_eq!(nvidia_driver("32.0.15.6614"), "566.14");
        assert_eq!(nvidia_driver("32.0.16.2147"), "621.47");
        assert_eq!(nvidia_driver("31.0.15.5222"), "552.22");
        assert_eq!(nvidia_driver("30.0.14.9649"), "496.49");
        assert_eq!(nvidia_driver("27.21.14.5671"), "456.71");
        assert_eq!(nvidia_driver("32.0.15.12"), "500.12");
        assert_eq!(nvidia_driver("1.2.3"), "1.2.3");
        assert_eq!(nvidia_driver(""), "");
    }

    #[test]
    fn card_names() {
        assert!(is_rtx_40_or_50("NVIDIA GeForce RTX 4090"));
        assert!(is_rtx_40_or_50("NVIDIA GeForce RTX 4060 Laptop GPU"));
        assert!(is_rtx_40_or_50("NVIDIA GeForce RTX5070 Ti"));
        assert!(is_rtx_40_or_50("nvidia geforce rtx 5090"));
        assert!(!is_rtx_40_or_50("NVIDIA GeForce RTX 3080"));
        // The script's pattern takes the workstation RTX 4000 too.
        assert!(is_rtx_40_or_50("NVIDIA RTX 4000 Ada Generation"));
        assert!(!is_rtx_40_or_50("NVIDIA GeForce RTX 40900"));
        assert!(!is_rtx_40_or_50("NVIDIA GeForce RTX 409"));
        assert!(!is_rtx_40_or_50("NVIDIA RTX A4000"));
        assert!(is_gtx_16("NVIDIA GeForce GTX 1660 SUPER"));
        assert!(is_gtx_16("NVIDIA GeForce GTX1650"));
        assert!(!is_gtx_16("NVIDIA GeForce GTX 1080"));
        assert!(is_rx_6_7_9("AMD Radeon RX 6800"));
        assert!(is_rx_6_7_9("AMD Radeon RX 7900 XTX"));
        assert!(is_rx_6_7_9("AMD Radeon RX 9070"));
        assert!(!is_rx_6_7_9("AMD Radeon RX 5700 XT"));
        assert!(!is_rx_6_7_9("AMD Radeon RX 580"));
        assert!(!is_rx_6_7_9("NVIDIA GeForce RTX 3080"));
    }

    #[test]
    fn vendors() {
        let nvidia = r"PCI\VEN_10DE&DEV_2216&SUBSYS_161219DA&REV_A1\4&2A43D483&0&0010";
        assert!(known_vendor(nvidia));
        assert_eq!(vendor_name(nvidia), "NVIDIA");
        assert!(known_vendor(r"PCI\ven_1002&DEV_73BF"));
        assert_eq!(vendor_name(r"PCI\ven_1002&DEV_73BF"), "AMD");
        assert_eq!(vendor_name(r"PCI\VEN_8086&DEV_4680"), "Intel");
        assert!(!known_vendor(r"ROOT\BasicDisplay\0000"));
        assert!(!known_vendor(r"PCI\VEN_1414&DEV_008C"));
    }

    #[test]
    fn heavy_programs_grouped() {
        let gb = 1u64 << 30;
        let list = [
            ("opera".to_string(), 2 * gb),
            ("Discord".to_string(), gb / 2),
            ("opera".to_string(), 3 * gb),
            ("discord".to_string(), gb / 2),
            ("Spotify".to_string(), gb / 10),
            ("explorer".to_string(), 9 * gb),
        ];
        let heavy = heavy_programs(&list);
        assert_eq!(
            heavy,
            [("opera".to_string(), 5.0), ("Discord".to_string(), 1.0)]
        );
    }

    #[test]
    fn rounding_and_drives() {
        assert_eq!(whole_gb(34_260_000_768), 32);
        assert_eq!(whole_gb(3 * (1u64 << 29)), 2); // 1.5 rounds to even
        assert_eq!(whole_gb(5 * (1u64 << 29)), 2); // 2.5 too
        assert_eq!(
            collapse_spaces("  Intel(R)  Xeon(R)\tCPU  "),
            "Intel(R) Xeon(R) CPU"
        );
        assert_eq!(
            drives(&[
                Path::new(r"C:\repo"),
                Path::new(r"c:\Users\x\AppData\Local")
            ]),
            ["C:"]
        );
        assert_eq!(
            drives(&[Path::new(r"D:\repo"), Path::new(r"C:\Users")]),
            ["C:", "D:"]
        );
        assert_eq!(
            drives(&[Path::new(r"\\server\share")]),
            Vec::<String>::new()
        );
    }
}
