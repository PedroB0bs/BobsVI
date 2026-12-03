# Checks this PC for what the Direct3D 12 runtime (d3d12/) needs to build and run, and installs what is missing,
# asking before each step. Setup.bat at the repository's root runs it in its own window.
#
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1                check, then offer each missing piece
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1 -CheckOnly     check and report; nothing is installed
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1 -Yes           install every missing piece unasked
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1 -Game <folder> also check your copy's folder
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1 -NoBuild       leave the runtime unbuilt
#   powershell -ExecutionPolicy Bypass -File scripts\setup-pc.ps1 -NoDlss        leave NVIDIA's DLSS files out
#
# What it installs, each only after a yes (or -Yes): Visual Studio 2022 Build Tools with the C++ workload and Rust
# (both through winget, from Microsoft's and the Rust project's own packages), the Rust toolchain pinned in
# d3d12\rust-toolchain.toml, NVIDIA's DLSS files (d3d12\scripts\get-nvidia-sdks.ps1), Microsoft's newer Direct3D 12
# runtime on Windows 10 (d3d12\scripts\get-d3d12.ps1) and the runtime itself (d3d12\scripts\build-nvidia.ps1).
# Of the game, only the sizes of the files game\xbox-1.0.2.1.json lists are read, and nothing of it goes online.
# Messages are in Portuguese when Windows is, else in English; LEONIDA_LANG=en (or pt) picks one, e.g. for a bug
# report, which the project wants in English. The exit code is the number of pieces still missing.
param(
    [switch]$CheckOnly,
    [switch]$Yes,
    [string]$Game = '',
    [switch]$NoBuild,
    [switch]$NoDlss
)

# Continue, not Stop: Windows PowerShell 5.1 turns a native tool's progress on stderr (rustup, cargo, winget) into a
# terminating error under Stop. Each step checks its own result instead.
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$repo = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $repo 'd3d12'
$leonida = Join-Path $runtime 'target\diag\leonida.exe'
$dlssLib = Join-Path $runtime 'nvidia-sdk\DLSS\lib\Windows_x86_64\x64\nvsdk_ngx_d.lib'
$agility = Join-Path $runtime 'target\diag\D3D12\D3D12Core.dll'

$inPortuguese = if ($env:LEONIDA_LANG) { $env:LEONIDA_LANG -like 'pt*' } else { (Get-UICulture).Name -like 'pt*' }
# PowerShell's names ignore case: a parameter $Pt here would hide a script variable $pt, hence the long name.
function T([string]$En, [string]$Pt) { if ($script:inPortuguese) { $Pt } else { $En } }

# Without a console to answer in (the launcher's log box, a pipe) nothing is asked and nothing installed.
$interactive = -not [Console]::IsInputRedirected
$missing = [System.Collections.Generic.List[string]]::new()

function Report([ValidateSet('ok', 'missing', 'warn', 'info')][string]$State, [string]$What, [string]$Note = '') {
    $tag = @{ ok = '   OK  '; missing = (T 'MISSING' ' FALTA '); warn = (T '  NOTE ' ' AVISO '); info = '  INFO ' }[$State]
    $color = @{ ok = 'Green'; missing = 'Red'; warn = 'Yellow'; info = 'Cyan' }[$State]
    Write-Host "[$tag] " -ForegroundColor $color -NoNewline
    Write-Host $What
    if ($Note) { foreach ($line in $Note -split "`n") { Write-Host "          $line" -ForegroundColor DarkGray } }
    if ($State -eq 'missing') { $missing.Add($What) }
}

function Ask([string]$Question) {
    if ($CheckOnly -or -not ($Yes -or $interactive)) { return $false }
    if ($Yes) { return $true }
    $answer = Read-Host "  $Question $(T '[Y/n]' '[S/n]')"
    return ($answer.Trim() -eq '' -or $answer.Trim() -match '^(y|yes|s|sim)$')
}

function Section([string]$Title) { Write-Host ''; Write-Host "== $Title ==" -ForegroundColor White }

# A winget install with its agreements accepted (the user said yes to this piece). $false when winget fails.
function Install-Winget([string]$Id, [string[]]$Extra = @()) {
    $wingetArgs = @('install', '--id', $Id, '--exact', '--source', 'winget',
        '--accept-package-agreements', '--accept-source-agreements') + $Extra
    # To the window, not into this function's result: a function returns everything its commands print.
    & winget @wingetArgs | Out-Host
    # 0 installed; -1978335189 (0x8A15002B) already installed with no newer version.
    return ($LASTEXITCODE -eq 0 -or $LASTEXITCODE -eq -1978335189)
}

# Runs one of the repository's fetch or build scripts: they throw when a download or a check fails, and that must
# not end this whole run. What is on disk afterwards decides what is reported.
function Invoke-Step([string]$Script, [hashtable]$Flags = @{}) {
    try {
        & $Script @Flags
    } catch {
        Write-Host "  $($_.Exception.Message)" -ForegroundColor Red
    }
}

# PATH as Windows now has it: an install in this run does not reach this window's copy by itself.
function Update-Path {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = ($machine, $user | Where-Object { $_ }) -join ';'
}

function Find-Cargo {
    $bin = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME 'bin' } else { Join-Path $env:USERPROFILE '.cargo\bin' }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path (Join-Path $bin 'cargo.exe'))) {
        $env:Path = "$bin;$env:Path"
    }
    return [bool](Get-Command cargo -ErrorAction SilentlyContinue)
}

function Find-VcTools {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path $vswhere)) { return $null }
    $path = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($path) { return $path }
    return $null
}

function Find-WindowsSdk {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\Lib'
    if (-not (Test-Path $kits)) { return $null }
    $lib = Get-ChildItem $kits -Directory | Sort-Object Name -Descending |
        Where-Object { Test-Path (Join-Path $_.FullName 'um\x64\kernel32.lib') } | Select-Object -First 1
    if ($lib) { return $lib.Name }
    return $null
}

$hasWinget = [bool](Get-Command winget -ErrorAction SilentlyContinue)

Write-Host (T 'Leonida: checking this PC for the Direct3D 12 runtime' 'Leonida: conferindo este PC para o runtime Direct3D 12')
if ($CheckOnly) { Write-Host (T '(check only: nothing is installed)' '(so conferindo: nada sera instalado)') }

# ---------------------------------------------------------------- Windows, CPU, memory, disk
Section (T 'This PC' 'Este PC')
$os = Get-CimInstance Win32_OperatingSystem
$build = [int]$os.BuildNumber
$windows10 = $build -lt 22000
if (-not [Environment]::Is64BitOperatingSystem) {
    Report missing (T 'A 64-bit Windows' 'Windows de 64 bits') (T 'The runtime is x64 only.' 'O runtime so roda em x64.')
} elseif ($build -lt 18363) {
    Report missing "Windows 10 1909+ (build $build)" (T 'Microsoft''s newer Direct3D 12 needs Windows 10 1909 or later: update Windows.' 'O Direct3D 12 novo da Microsoft precisa do Windows 10 1909 ou mais novo: atualize o Windows.')
} else {
    $name = if ($windows10) { 'Windows 10' } else { 'Windows 11' }
    Report ok "$name (build $build), 64-bit"
}

if (-not ('LeonidaSetup.Cpu' -as [type])) {
    Add-Type -Namespace LeonidaSetup -Name Cpu -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature);'
}
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$avx = [LeonidaSetup.Cpu]::IsProcessorFeaturePresent(39)
$avx2 = [LeonidaSetup.Cpu]::IsProcessorFeaturePresent(40)
$cpuName = ($cpu.Name -replace '\s+', ' ').Trim()
$threads = (Get-CimInstance Win32_Processor | Measure-Object NumberOfLogicalProcessors -Sum).Sum
if ($avx2) {
    Report ok "$cpuName ($threads threads), AVX2"
} elseif ($avx) {
    Report missing "$cpuName (AVX2)" (T 'The game''s code needs AVX2 (Intel Haswell / AMD Zen or newer); this CPU has only AVX.' 'O codigo do jogo precisa de AVX2 (Intel Haswell / AMD Zen ou mais novo); este processador so tem AVX.')
} else {
    Report warn "$cpuName" (T 'Windows did not say whether this CPU has AVX2, which the game''s code needs.' 'O Windows nao informou se este processador tem AVX2, que o codigo do jogo precisa.')
}
if ($cpu.Manufacturer -eq 'GenuineIntel') {
    Report info (T 'Intel CPU: works' 'Processador Intel: funciona') (T 'The game uses four AMD-only instructions; the runtime steps over them on Intel.' 'O jogo usa quatro instrucoes so de AMD; o runtime contorna elas em processadores Intel.')
}
Report info (T 'One CPU thread limits the frame rate as much as the graphics card' 'Uma UNICA thread do processador limita o FPS tanto quanto a placa de video') (T "It is the thread that hands the game's work to the card. The README's numbers come from a Ryzen 5 7600X;`nslower cores give fewer frames, and more cores do not make up for it." "E a thread que entrega o trabalho do jogo para a placa. Os numeros do README vem de um Ryzen 5 7600X;`nnucleos mais lentos dao menos quadros, e mais nucleos nao compensam.")

$ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
if ($ramGb -lt 16) {
    Report warn "$ramGb GB RAM" (T 'The measured machines have 32 GB; with less than 16 GB the game may run out of memory.' 'As maquinas medidas tem 32 GB; com menos de 16 GB o jogo pode ficar sem memoria.')
} else {
    Report ok "$ramGb GB RAM"
}

# The runtime's own process holds 40 to 46 GB of private memory in long sessions (d3d12/docs/findings.md, "What is
# next"), more than a 32 GB PC has: the rest must fit in the page file, or Windows refuses the next allocation
# (0x8007000E) and the game stops. RAM plus page file is the commit limit; 64 GB leaves room for Windows and the rest.
$os = Get-CimInstance Win32_OperatingSystem
$commitGb = [math]::Round($os.TotalVirtualMemorySize * 1KB / 1GB)
$autoPagefile = (Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile
if ($autoPagefile) {
    Report ok (T "Page file managed by Windows ($commitGb GB with the RAM now; it grows when needed)" "Arquivo de paginacao gerenciado pelo Windows ($commitGb GB junto com a RAM agora; cresce quando precisa)")
} elseif ($commitGb -lt 64) {
    Report warn (T "RAM + page file: $commitGb GB, a fixed size" "RAM + arquivo de paginacao: $commitGb GB, tamanho fixo") (T "The game's process reaches 40 to 46 GB in long sessions; past the limit Windows refuses memory and the game`nstops. Let Windows manage the page file (it then grows when needed; it takes effect after a restart)." "O processo do jogo chega a 40-46 GB em sessoes longas; passando do limite, o Windows nega memoria e o jogo`npara. Deixe o Windows gerenciar o arquivo de paginacao (ai ele cresce quando precisa; vale depois de reiniciar).")
    if (Ask (T 'Let Windows manage the page file now (asks for administrator rights; restart afterwards)?' 'Deixar o Windows gerenciar o arquivo de paginacao agora (pede permissao de administrador; reinicie depois)?')) {
        $set = 'Get-CimInstance Win32_ComputerSystem | Set-CimInstance -Property @{ AutomaticManagedPagefile = $true }'
        try {
            $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $set
            if ($p.ExitCode -eq 0 -and (Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile) {
                Report ok (T 'Page file: managed by Windows from the next restart' 'Arquivo de paginacao: gerenciado pelo Windows a partir da proxima reinicializacao')
            } else {
                Report warn (T 'The page file was not changed' 'O arquivo de paginacao nao foi alterado')
            }
        } catch {
            Report warn (T 'The page file was not changed (administrator rights refused)' 'O arquivo de paginacao nao foi alterado (permissao de administrador negada)')
        }
    }
} else {
    Report ok (T "RAM + page file: $commitGb GB" "RAM + arquivo de paginacao: $commitGb GB")
}

# Programs that keep gigabytes of RAM while the game runs (the game needs all it can get on a 32 GB PC).
$heavy = @(Get-Process -Name 'Discord', 'opera', 'opera_gx', 'chrome', 'msedge', 'firefox', 'brave', 'Spotify', 'steamwebhelper' -ErrorAction SilentlyContinue |
        Group-Object ProcessName | ForEach-Object {
            [pscustomobject]@{ Name = $_.Name; Gb = ($_.Group | Measure-Object WorkingSet64 -Sum).Sum / 1GB }
        } | Where-Object { $_.Gb -ge 0.2 } | Sort-Object Gb -Descending)
if ($heavy.Count) {
    $list = ($heavy | ForEach-Object { '{0} {1:N1} GB' -f $_.Name, $_.Gb }) -join ', '
    Report info (T "Close before playing: $list" "Feche antes de jogar: $list") (T 'Every gigabyte they hold is one the game takes from the disk instead.' 'Cada gigabyte que eles seguram e um que o jogo vai buscar no disco.')
}
if (([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Report warn (T 'This window runs as administrator' 'Esta janela esta rodando como administrador') (T "Open the launcher with a plain double-click: NVIDIA's driver keeps an administrator's shader cache in`nanother folder, and the game then compiles its shaders again while it runs." "Abra o launcher com dois cliques normais: o driver da NVIDIA guarda o cache de shaders do administrador`nem outra pasta, e o jogo recompila os shaders enquanto roda.")
}

$drives = @((Split-Path -Qualifier $repo), (Split-Path -Qualifier $env:LOCALAPPDATA)) | Sort-Object -Unique
foreach ($drive in $drives) {
    $free = [math]::Round((Get-PSDrive ($drive.TrimEnd(':'))).Free / 1GB)
    if ($free -lt 20) {
        Report warn "$drive $free GB $(T 'free' 'livres')" (T 'The build tools, the build and the shader caches take 15 to 20 GB together.' 'As ferramentas de compilacao, o build e os caches de shader ocupam de 15 a 20 GB juntos.')
    } else {
        Report ok "$drive $free GB $(T 'free' 'livres')"
    }
}

# ---------------------------------------------------------------- graphics card
Section (T 'Graphics card' 'Placa de video')
$gpus = @(Get-CimInstance Win32_VideoController | Where-Object { $_.PNPDeviceID -match 'VEN_(10DE|1002|8086)' })
$nvidiaRtx = $false
$fsrCandidate = $false   # a card for AMD's FSR 3 frame generation: RTX 20 and 30, Radeon RX 6000 and newer
foreach ($gpu in $gpus) {
    $gpuName = $gpu.Name.Trim()
    if ($gpuName -match 'Basic Display|Basic Render') {
        # Without its maker's driver Windows calls every card this: neither its model nor its driver can be told.
        $maker = @{ '10DE' = 'NVIDIA'; '1002' = 'AMD'; '8086' = 'Intel' }[([regex]::Match($gpu.PNPDeviceID, 'VEN_([0-9A-F]{4})').Groups[1].Value)]
        Report missing (T "$maker's driver for this card" "Driver da $maker para esta placa") (T "Windows runs it with its basic display driver: install the $maker driver, then run this again." "O Windows esta usando o driver basico de video: instale o driver da $maker e rode isto de novo.")
        continue
    }
    if ($gpu.PNPDeviceID -match 'VEN_10DE') {
        # NVIDIA's driver 32.0.15.6614 is 566.14: the last digit of the third part and the fourth part.
        $parts = $gpu.DriverVersion -split '\.'
        $driver = if ($parts.Count -eq 4) { $v = $parts[2].Substring($parts[2].Length - 1) + $parts[3].PadLeft(4, '0'); "$($v.Substring(0, 3)).$($v.Substring(3))" } else { $gpu.DriverVersion }
        if ($gpuName -match 'RTX') {
            $nvidiaRtx = $true
            if ($gpuName -match 'RTX\s*(40|50)\d{2}\b' -and $gpuName -notmatch 'Quadro') {
                Report ok "$gpuName (driver $driver)" (T 'DLSS and DLSS frame generation.' 'DLSS e geracao de quadros do DLSS.')
            } else {
                $fsrCandidate = $true
                Report ok "$gpuName (driver $driver)" (T "DLSS yes. DLSS frame generation is RTX 40/50 only: AMD's FSR 3 frame generation (-FsrFrameGen)`nworks here with AMD's two DLLs in d3d12\amd-sdk\FidelityFX\bin (d3d12\README.md)." "DLSS sim. A geracao de quadros do DLSS e so para RTX 40/50: a do FSR 3 da AMD (-FsrFrameGen)`nfunciona aqui com as duas DLLs da AMD em d3d12\amd-sdk\FidelityFX\bin (d3d12\README.md).")
            }
        } elseif ($gpuName -match 'GTX\s*16') {
            Report warn "$gpuName (driver $driver)" (T 'Mesh shaders yes, DLSS no: the picture is stretched to the screen.' 'Mesh shaders sim, DLSS nao: a imagem e esticada para a tela.')
        } else {
            Report missing $gpuName (T 'Needs shader model 6.6 and mesh shaders: an NVIDIA RTX 20 or newer (or GTX 16).' 'Precisa de shader model 6.6 e mesh shaders: uma NVIDIA RTX 20 ou mais nova (ou GTX 16).')
        }
    } elseif ($gpu.PNPDeviceID -match 'VEN_1002') {
        if ($gpuName -match 'RX\s*(6|7|9)\d{3}') {
            $fsrCandidate = $true
            Report ok "$gpuName (driver $($gpu.DriverVersion))" (T 'Measured on a Radeon RX 6800 (README).' 'Medido numa Radeon RX 6800 (README).')
        } else {
            Report warn $gpuName (T 'Needs shader model 6.6 and mesh shaders: an AMD RX 6000 (RDNA 2) or newer.' 'Precisa de shader model 6.6 e mesh shaders: uma AMD RX 6000 (RDNA 2) ou mais nova.')
        }
    } else {
        Report warn $gpuName (T 'Intel graphics are not measured; an integrated chip is far too slow for the game.' 'Placas Intel nao foram medidas; um chip integrado e lento demais para o jogo.')
    }
}
if ($gpus.Count -eq 0) {
    Report missing (T 'A Direct3D 12 graphics card' 'Uma placa de video Direct3D 12') (T 'Windows lists no NVIDIA, AMD or Intel card.' 'O Windows nao lista nenhuma placa NVIDIA, AMD ou Intel.')
} elseif ($gpus.Count -gt 1) {
    Report warn (T 'More than one graphics card' 'Mais de uma placa de video') (T "Name the one to play on: Launcher > Settings > Adapter, or -Adapter '3080' (part of its name).`nWindows' default can be the integrated one, where DLSS cannot start." "Escolha a placa do jogo: Launcher > Settings > Adapter, ou -Adapter '3080' (parte do nome).`nA placa padrao do Windows pode ser a integrada, onde o DLSS nao inicia.")
}

# ---------------------------------------------------------------- build tools
Section (T 'To build the runtime' 'Para compilar o runtime')

$vc = Find-VcTools
$sdk = Find-WindowsSdk
if ($vc -and $sdk) {
    Report ok (T 'Visual Studio C++ build tools' 'Ferramentas C++ do Visual Studio') "$vc; Windows SDK $sdk"
} else {
    $what = T 'Visual Studio 2022 Build Tools with "Desktop development with C++"' 'Visual Studio 2022 Build Tools com "Desenvolvimento para desktop com C++"'
    if ($hasWinget -and (Ask (T "Install $what now (about 7 GB, Microsoft's installer asks for administrator rights)?" "Instalar $what agora (cerca de 7 GB; o instalador da Microsoft pede permissao de administrador)?"))) {
        Write-Host (T '  Installing: this takes 10 to 30 minutes ...' '  Instalando: leva de 10 a 30 minutos ...')
        # Its exit code can say "restart needed" after a good install: what is on disk decides.
        $null = Install-Winget 'Microsoft.VisualStudio.2022.BuildTools' @('--override', '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
        $vc = Find-VcTools
        $sdk = Find-WindowsSdk
        if ($vc -and $sdk) {
            Report ok $what "$vc; Windows SDK $sdk"
        } else {
            Report missing $what (T 'The install did not finish. If Visual Studio is already here, open the Visual Studio Installer, Modify, and tick "Desktop development with C++".' 'A instalacao nao terminou. Se o Visual Studio ja esta instalado, abra o Visual Studio Installer, Modificar, e marque "Desenvolvimento para desktop com C++".')
        }
    } else {
        Report missing $what (T 'https://visualstudio.microsoft.com/visual-cpp-build-tools/ : tick "Desktop development with C++".' 'https://visualstudio.microsoft.com/visual-cpp-build-tools/ : marque "Desenvolvimento para desktop com C++".')
    }
}

$toolchain = ((Get-Content (Join-Path $runtime 'rust-toolchain.toml')) | Select-String '^\s*channel\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$hasCargo = Find-Cargo
if (-not $hasCargo) {
    if ($hasWinget -and (Ask (T 'Install Rust (rustup, from the Rust project) now?' 'Instalar o Rust (rustup, do projeto Rust) agora?'))) {
        if (Install-Winget 'Rustlang.Rustup') { Update-Path }
        $hasCargo = Find-Cargo
    }
}
if ($hasCargo -and -not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    # A cargo without rustup (Rust's own installer, a package manager) cannot take the pinned version by itself.
    Report warn "Rust $toolchain" (T "cargo is here without rustup: the build wants Rust $toolchain (d3d12\rust-toolchain.toml).`nIf the build fails, install Rust through https://rustup.rs/ instead." "O cargo esta instalado sem o rustup: o build quer o Rust $toolchain (d3d12\rust-toolchain.toml).`nSe o build falhar, instale o Rust pelo https://rustup.rs/.")
} elseif ($hasCargo) {
    $installed = (& rustup toolchain list) -join "`n"
    if ($installed -match [regex]::Escape($toolchain)) {
        Report ok "Rust $toolchain"
    } elseif (Ask (T "Install the Rust $toolchain toolchain the runtime is pinned to (about 300 MB)?" "Instalar o Rust $toolchain, a versao fixada pelo runtime (cerca de 300 MB)?")) {
        & rustup toolchain install $toolchain --profile minimal
        if ($LASTEXITCODE -eq 0) { & rustup component add rustfmt clippy --toolchain $toolchain }
        if ($LASTEXITCODE -eq 0) { Report ok "Rust $toolchain" } else { Report missing "Rust $toolchain" (T 'rustup could not install it (see above).' 'O rustup nao conseguiu instalar (veja acima).') }
    } else {
        Report warn "Rust $toolchain" (T 'Rust is here; the first build fetches this version by itself.' 'O Rust esta instalado; o primeiro build baixa esta versao sozinho.')
    }
} else {
    Report missing 'Rust' (T 'https://rustup.rs/ (then open a new window).' 'https://rustup.rs/ (depois abra uma janela nova).')
}

if (-not $hasWinget -and -not ($vc -and $sdk -and $hasCargo)) {
    Report warn (T 'winget is not here, so nothing could be installed for you' 'O winget nao esta instalado, entao nada pode ser instalado por voce') (T 'Install "App Installer" from the Microsoft Store, or install the pieces above from their links.' 'Instale o "Instalador de Aplicativo" da Microsoft Store, ou instale as pecas acima pelos links.')
}

# ---------------------------------------------------------------- NVIDIA's files, the build, Windows 10's Direct3D 12
Section (T 'Runtime files' 'Arquivos do runtime')
if ($nvidiaRtx -and -not $NoDlss) {
    if (Test-Path $dlssLib) {
        Report ok (T "NVIDIA's DLSS files" 'Arquivos do DLSS da NVIDIA') (Split-Path (Split-Path (Split-Path (Split-Path $dlssLib))))
    } elseif (Ask (T "Fetch NVIDIA's DLSS files (about 70 MB, from NVIDIA's GitHub, under NVIDIA's licences)?" 'Baixar os arquivos do DLSS da NVIDIA (cerca de 70 MB, do GitHub da NVIDIA, sob as licencas da NVIDIA)?')) {
        Invoke-Step (Join-Path $runtime 'scripts\get-nvidia-sdks.ps1')
        if (Test-Path $dlssLib) { Report ok (T "NVIDIA's DLSS files" 'Arquivos do DLSS da NVIDIA') } else { Report missing (T "NVIDIA's DLSS files" 'Arquivos do DLSS da NVIDIA') (T 'The download failed (see above).' 'O download falhou (veja acima).') }
    } else {
        Report warn (T "NVIDIA's DLSS files" 'Arquivos do DLSS da NVIDIA') (T 'Without them the game runs, stretched to the screen. d3d12\Get-NVIDIA-DLSS.cmd fetches them.' 'Sem eles o jogo roda, com a imagem esticada. d3d12\Get-NVIDIA-DLSS.cmd baixa eles.')
    }
}

if ($fsrCandidate) {
    # Optional and never downloaded here: AMD's signed DLLs, which play-nvidia.ps1 -FsrFrameGen looks for there.
    $fsrDir = Join-Path $runtime 'amd-sdk\FidelityFX\bin'
    $fsrDlls = 'amd_fidelityfx_loader_dx12.dll', 'amd_fidelityfx_framegeneration_dx12.dll'
    $fsrName = T "AMD's FSR 3 frame generation DLLs (optional)" 'DLLs do Frame Gen FSR 3 da AMD (opcional)'
    if (@($fsrDlls | Where-Object { -not (Test-Path (Join-Path $fsrDir $_)) }).Count -eq 0) {
        Report ok $fsrName (T "$fsrDir`nLauncher > Settings > Frame generation: FSR 3." "$fsrDir`nLauncher > Settings > Frame generation: FSR 3.")
    } else {
        Report info $fsrName (T "For -FsrFrameGen (twice the frames shown): AMD's signed $($fsrDlls -join ' and ')`nfrom the FidelityFX SDK's bin folder (AMD's GitHub), into $fsrDir." "Para o -FsrFrameGen (o dobro de quadros na tela): as DLLs assinadas da AMD $($fsrDlls -join ' e ')`nda pasta bin do FidelityFX SDK (GitHub da AMD), em $fsrDir.")
    }
}

$canBuild = (Find-VcTools) -and (Find-WindowsSdk) -and (Find-Cargo)
$builtWith = Join-Path $runtime 'target\diag\built-with.txt'
$staleDlss = (Test-Path $leonida) -and (Test-Path $dlssLib) -and -not $NoDlss -and (Test-Path $builtWith) -and -not ((Get-Content $builtWith -Raw) -match 'dlss')
if ((Test-Path $leonida) -and -not $staleDlss) {
    Report ok (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') $leonida
} elseif ($staleDlss -and -not $canBuild) {
    # play-nvidia.ps1 runs the build that is here as it is: only DLSS waits for the tools.
    Report warn (T 'The runtime (leonida.exe), built without DLSS' 'O runtime (leonida.exe), compilado sem DLSS') (T 'It runs as it is; building it again with DLSS needs the C++ build tools and Rust above.' 'Ele roda assim; compilar de novo com DLSS precisa das ferramentas C++ e do Rust acima.')
} elseif ($NoBuild) {
    Report warn (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') (T 'Not built (-NoBuild): PLAY builds it the first time.' 'Nao compilado (-NoBuild): o PLAY compila na primeira vez.')
} elseif (-not $canBuild) {
    Report missing (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') (T 'It is built once the C++ build tools and Rust above are here.' 'Ele e compilado quando as ferramentas C++ e o Rust acima estiverem instalados.')
} elseif (Ask $(if ($staleDlss) { T 'Build the runtime again, now with DLSS (a few minutes)?' 'Compilar o runtime de novo, agora com DLSS (alguns minutos)?' } else { T 'Build the runtime now (10 to 30 minutes the first time; crates come from crates.io)?' 'Compilar o runtime agora (10 a 30 minutos na primeira vez; as bibliotecas vem do crates.io)?' })) {
    $flags = @{}
    if ($NoDlss) { $flags.NoDlss = $true }
    $global:LASTEXITCODE = 1   # a build that throws before cargo runs leaves no code of its own
    Invoke-Step (Join-Path $runtime 'scripts\build-nvidia.ps1') $flags
    if ($LASTEXITCODE -eq 0 -and (Test-Path $leonida)) {
        Report ok (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') $leonida
    } else {
        Report missing (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') (T 'The build failed: the error is above.' 'O build falhou: o erro esta acima.')
    }
} else {
    Report warn (T 'The runtime (leonida.exe)' 'O runtime (leonida.exe)') (T 'Not built yet: PLAY builds it the first time.' 'Ainda nao compilado: o PLAY compila na primeira vez.')
}

if ($windows10) {
    $agilityName = T "Microsoft's newer Direct3D 12 (Windows 10 needs it)" 'O Direct3D 12 novo da Microsoft (o Windows 10 precisa)'
    if (Test-Path $agility) {
        Report ok $agilityName $agility
    } elseif (Ask (T 'Fetch it (about 22 MB, from nuget.org, checked against Microsoft''s signature)?' 'Baixar agora (cerca de 22 MB, do nuget.org, conferido pela assinatura da Microsoft)?')) {
        Invoke-Step (Join-Path $runtime 'scripts\get-d3d12.ps1')
        if (Test-Path $agility) { Report ok $agilityName $agility } else { Report missing $agilityName (T 'The download failed (see above).' 'O download falhou (veja acima).') }
    } else {
        Report missing $agilityName (T "Windows 10's own stops at shader model 6.5 and the game closes within seconds.`nd3d12\Get-D3D12.cmd fetches it." "O do proprio Windows 10 para no shader model 6.5 e o jogo fecha em segundos.`nd3d12\Get-D3D12.cmd baixa ele.")
    }
}

# ---------------------------------------------------------------- your copy
Section (T 'Your copy of the game' 'Sua copia do jogo')
if (-not $Game) {
    $settingsFile = Join-Path $env:APPDATA 'Leonida\launcher.json'
    if (Test-Path $settingsFile) {
        # The launcher writes UTF-8 without a BOM, which Windows PowerShell would read in the ANSI code page.
        try { $Game = [string](Get-Content $settingsFile -Raw -Encoding UTF8 | ConvertFrom-Json).game_dir } catch { $Game = '' }
    }
}
if (-not $Game) {
    Report info (T 'No game folder chosen yet' 'Nenhuma pasta do jogo escolhida ainda') (T 'Launcher.bat > Settings > Game folder: the folder of your own Xbox Series package (1.0.2.1).' 'Launcher.bat > Settings > Game folder: a pasta do seu pacote de Xbox Series (1.0.2.1).')
} elseif (-not (Test-Path -LiteralPath $Game -PathType Container)) {
    # A folder on a drive that is not there (an unplugged disk) included: Join-Path fails on a missing drive.
    Report missing (T 'The game folder' 'A pasta do jogo') (T "$Game is not there (an external drive unplugged?)." "$Game nao existe (um HD externo desconectado?).")
} else {
    # As make_game.py's check: every file of the version manifest there, at its size (sizes only, nothing is read).
    $manifest = Get-Content (Join-Path $repo 'game\xbox-1.0.2.1.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $bad = @($manifest.files.PSObject.Properties | Where-Object {
            $file = Join-Path $Game $_.Name
            -not (Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -ne [long]$_.Value.size
        } | ForEach-Object Name)
    $count = @($manifest.files.PSObject.Properties).Count
    if (-not (Test-Path -LiteralPath (Join-Path $Game $manifest.expected_exe) -PathType Leaf)) {
        Report missing (T "$($manifest.expected_exe) in the game folder" "$($manifest.expected_exe) na pasta do jogo") $Game
    } elseif ($bad.Count) {
        $shown = ($bad | Select-Object -First 3) -join ', '
        Report warn "$Game" (T "$($bad.Count) of the $count files of version $($manifest.version) are missing or of another size ($shown ...):`nthe runtime supports that version only, complete and unmodified." "$($bad.Count) dos $count arquivos da versao $($manifest.version) faltam ou tem outro tamanho ($shown ...):`no runtime so suporta essa versao, completa e sem modificacoes.")
    } else {
        Report ok (T "Your copy: the $count files of version $($manifest.version), at their sizes" "Sua copia: os $count arquivos da versao $($manifest.version), nos tamanhos certos") $Game
    }
}

# ---------------------------------------------------------------- the summary
Write-Host ''
if ($missing.Count -eq 0) {
    Write-Host (T 'Ready. Double-click Launcher.bat and press PLAY.' 'Tudo pronto. Abra o Launcher.bat e aperte PLAY.') -ForegroundColor Green
} else {
    Write-Host (T "Still missing ($($missing.Count)):" "Ainda falta ($($missing.Count)):") -ForegroundColor Red
    foreach ($item in $missing) { Write-Host "  - $item" }
    if ($CheckOnly -or -not $interactive) {
        Write-Host (T 'Setup.bat installs them, asking before each one.' 'O Setup.bat instala, perguntando antes de cada um.')
    }
}
exit $missing.Count
