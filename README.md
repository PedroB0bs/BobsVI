# BobsVI

O BobsVI roda a versão de Xbox Series do Grand Theft Auto VI no Windows a partir da sua própria cópia. Ele nasceu do
[Leonida](https://github.com/ProjectLeonida/mandy) (GPL-3.0) e dos projetos que o Leonida credita (lista no fim), e
desde 3/12/2026 tudo aqui tem o nome BobsVI: o runtime, o launcher, os crates, as configurações (`BOBSVI_*`) e as
pastas. **Tudo o que você usa para jogar é Rust**:

| Parte | Onde |
|---|---|
| o runtime Direct3D 12 (`bobsvi-runtime.exe`) | [`d3d12/`](d3d12/README.md) |
| o launcher, o início do jogo e a compilação do runtime (`bobsvi.exe`) | `d3d12/apps/bobsvi` |
| a verificação do PC e os downloads (DLSS, Direct3D 12 novo) | `d3d12/crates/bobsvi-setup` |
| os ícones de botões de teclado e PlayStation | `d3d12/crates/bobsvi-glyphs` |

Os arquivos `.bat` e `.cmd` só compilam e abrem o `bobsvi.exe`: não precisa de Python nem de PowerShell. O perfil de
configurações (`profiles/bobsvi.txt`) foi medido num PC com Xeon E5-2650 v3, RTX 3080 10 GB e 32 GB de RAM. O que
mudou em relação ao original, e os números de cada mudança, estão em [docs/bobsvi.md](docs/bobsvi.md). A mais
recente: as texturas são descompactadas com AVX2 duas vezes mais rápido, e nesse PC o quadro médio dos primeiros
cinco minutos no mundo caiu de 64,3 para 59,2 ms (de 15,6 para 16,9 fps).

> [!IMPORTANT]
> Este repositório **não contém o jogo, chaves nem executável**, e não explica como consegui-los. Você precisa da sua
> própria cópia, com os arquivos já legíveis no disco. Nada aqui descriptografa ou contorna proteção, e nada acessa a
> internet enquanto o jogo roda. Shaders traduzidos, caches e saves são gerados a partir do seu jogo e ficam no seu
> PC: nunca compartilhe esses arquivos.

## Jeito mais fácil: baixe pronto

Em **[Releases](https://github.com/PedroB0bs/BobsVI/releases/latest)** tem um ZIP com o launcher e o runtime já
compilados pelo GitHub a partir deste código: **não precisa de Rust nem de Visual Studio**.

1. Baixe o `BobsVI-...-windows-x64.zip` da versão mais nova e extraia numa pasta (por exemplo `C:\BobsVI`).
2. **Só no Windows 10:** dê dois cliques em `d3d12\Get-D3D12.cmd` (baixa da Microsoft o Direct3D 12 novo, cerca de
   22 MB).
3. Dê dois cliques em **`BobsVI.bat`**, como usuário normal e não como administrador. Em **Settings**, escolha em
   **Game folder** a pasta do jogo e clique em **PLAY**.

Na primeira partida a imagem pode ficar preta ou cinza e muito lenta por alguns minutos enquanto os shaders compilam;
das próximas vezes ela já abre normal.

O ZIP vem **sem DLSS**: a biblioteca da NVIDIA fica dentro do executável, e um programa GPL não pode ser distribuído
com ela. Sem DLSS, no perfil Series S a imagem do jogo (720p) é esticada até a tela; o FSR 3 Frame Generation
funciona igual (passo 5 da instalação abaixo). Para ter DLSS, compile no seu PC seguindo a instalação abaixo: o
`Setup.bat` cuida de tudo. Se você já baixou o ZIP, apague o `PREBUILT.txt` da pasta antes, para o `BobsVI.bat`
voltar a compilar.

## O que você precisa

- **A sua cópia** do pacote de Xbox Series, versão **1.0.2.1**: a pasta que tem o `game_scarlett_master.exe`.
- **Windows 10 ou 11, 64 bits**, com um processador que tenha AVX2.
- **Uma placa de vídeo Direct3D 12** com shader model 6.6 e mesh shaders (NVIDIA ou AMD). O DLSS precisa de uma
  NVIDIA RTX.
- Só para compilar você mesmo (com DLSS): **[Rust](https://rustup.rs)** e **Visual Studio 2022 Build Tools** com
  *Desenvolvimento para desktop com C++*: o launcher e o runtime são compilados no seu PC na primeira vez. Se faltar
  algum dos dois, o `BobsVI.bat` oferece instalar pelo winget, perguntando antes.

## Instalação compilando no seu PC (só uma vez)

1. Baixe o repositório:

   ```powershell
   git clone https://github.com/PedroB0bs/BobsVI
   ```

   Ou use **Code → Download ZIP** nesta página e extraia numa pasta.
2. Dê dois cliques em **`Setup.bat`**. Na primeira vez ele compila o launcher (alguns minutos). Depois verifica o PC
   (Windows, AVX2, placa de vídeo, memória e disco) e instala o que faltar, perguntando antes de cada item.
   `Setup.bat --check-only` só mostra o que falta, sem instalar nada.
3. **Placa NVIDIA:** dê dois cliques em `d3d12\Get-NVIDIA-DLSS.cmd`. Ele baixa do GitHub da NVIDIA os arquivos do
   DLSS (cerca de 70 MB) para `d3d12\nvidia-sdk\`. Sem eles o jogo roda do mesmo jeito, só que sem DLSS.
4. **Só no Windows 10:** dê dois cliques em `d3d12\Get-D3D12.cmd`. O Direct3D 12 do Windows 10 vai só até o shader
   model 6.5, e ele baixa da Microsoft o runtime mais novo (Agility SDK).
5. **Opcional, geração de quadros em RTX 20 e 30 (FSR 3):** o DLSS Frame Generation só funciona em RTX 40 e 50. Nas
   séries 20 e 30 dá para usar o FSR 3 da AMD. Para isso, coloque as duas DLLs assinadas do FidelityFX SDK da AMD,
   `amd_fidelityfx_loader_dx12.dll` e `amd_fidelityfx_framegeneration_dx12.dll`, em `d3d12\amd-sdk\FidelityFX\bin\`.

## Jogando

1. Dê dois cliques em **`BobsVI.bat`**, como usuário normal e **não como administrador**. Como administrador, o
   driver da NVIDIA guarda o cache de shaders em outra pasta e o jogo recompila tudo enquanto roda. Depois de
   atualizar o repositório, ele recompila o launcher sozinho.
2. Na primeira vez, vá em **Settings** e escolha em **Game folder** a pasta do jogo. Numa RTX 20 ou 30, o perfil foi
   medido com:
   - **Console profile:** `Series S`
   - **DLSS:** ligado
   - **Frame generation:** `FSR 3`, se você fez o passo 5
   - **Prepare shaders before starting:** ligado
3. Clique em **PLAY**. Na primeira vez:
   - o runtime é compilado (alguns minutos);
   - todos os shaders do jogo são traduzidos para um cache antes de abrir.

   Das próximas vezes isso leva segundos.
4. Opcional: em **Tools**, **Build the faster runtime** compila a versão `play`, com o mesmo código otimizado entre
   os crates. É uma compilação demorada. Depois que ela existe, o BobsVI passa a usá-la sozinho.

Também dá para usar pela linha de comando, sem a janela (na pasta do repositório):

```powershell
.\BobsVI.bat play --game "D:\caminho\do\jogo" --series-s --fsr-frame-gen --settings-file profiles\bobsvi.txt
```

| Comando | Faz |
|---|---|
| `BobsVI.bat` | abre a janela |
| `BobsVI.bat play ...` | inicia o jogo; `--dry-run` mostra as configurações e para, `--help` lista as opções |
| `BobsVI.bat build --profile play` | compila o runtime mais rápido |
| `BobsVI.bat setup [--check-only]` | verifica o PC e instala o que falta (o `Setup.bat`) |
| `BobsVI.bat get-dlss` e `BobsVI.bat get-d3d12` | baixam o DLSS e o Direct3D 12 novo (os dois `.cmd`) |
| `BobsVI.bat glyphs --game <pasta>` | gera os ícones de botões (o `play` já faz isso sozinho) |

### Dentro do jogo

| Tecla | Faz |
|---|---|
| clique na janela | o jogo passa a usar o mouse |
| **Esc** | pausa e solta o mouse |
| **F1** | configurações do runtime (as marcadas como LIVE mudam na hora) |
| **F3** | painel de números (quadros por segundo, tempos) |
| **F4** | menu de trainer |

O teclado e o mouse seguem o layout do GTA V no PC; a tabela completa está em
[d3d12/README.md](d3d12/README.md#keyboard-and-mouse). Controles de Xbox e PlayStation também funcionam.

## O perfil do BobsVI (`profiles/bobsvi.txt`)

Cada linha `BOBSVI_NOME=valor` é aplicada toda vez que você inicia pelo `BobsVI.bat`, e vale mais que o que estiver
salvo no menu F1. Para voltar ao padrão do runtime, apague a linha. Para jogar sem o perfil, use o `Launcher.bat`,
que é o mesmo launcher sem ele.

| Linha | O que faz |
|---|---|
| `BOBSVI_COMMIT_FLOOR=1` | quando sobram menos de 4 GB para o Windows alocar, solta as cópias de texturas que a placa não usa há 2,5 s, em vez de o jogo fechar por falta de memória |
| `BOBSVI_PIPELINE_WAIT_MS=1000` | cada quadro espera no máximo 1 s por pipelines que ainda estão sendo criados; objetos novos podem aparecer um instante depois |
| `BOBSVI_D3D12_DRED=light` | guarda o rastro de comandos da placa, para que uma perda do dispositivo diga onde parou; com ele, a cutscene da prisão passou do ponto em que a placa caía |
| `BOBSVI_CARD_ROOM_FOR_TARGETS_MB=1536` e `..._SETTLE_MS=20000` | reserva 1,5 GB da placa para os render targets em vez de 3 GB, e libera essa reserva quando eles param de crescer: sobra mais memória de vídeo para texturas |
| `BOBSVI_NULL_SAMPLER_LINEAR=1` | lê com filtro linear as texturas cujo sampler o jogo não descreveu, o que tira degraus e faixas de cor |
| `BOBSVI_SUBMIT_SENDER=1` | entrega as listas prontas ao driver numa thread separada, enquanto a próxima é preparada |
| `BOBSVI_SUBMIT_CORE=1` | dá um núcleo físico só para a thread que envia os quadros à placa (`bobsvi-submit`) |
| `BOBSVI_ASK_GAP_KB=256` | junta as consultas de memória escrita (write watch) só quando estão a menos de 256 KB; no total é menos trabalho |

Esses valores foram medidos naquele Xeon. Em outro PC eles podem ajudar menos ou nada, e você pode apagar qualquer
linha.

## Onde ficam as coisas

| O quê | Onde |
|---|---|
| caches de shaders e saves | `%LOCALAPPDATA%\BobsVI\d3d12` |
| logs (com *Log to a file* ligado) | `%LOCALAPPDATA%\BobsVI\logs` |
| configurações do launcher | `%APPDATA%\BobsVI\launcher.json` |
| o launcher compilado | `d3d12\target\release\bobsvi.exe` |

Antes de trocar de versão, faça uma cópia da pasta de saves.

### Se você usava antes da troca de nome (Leonida)

- Na primeira vez que você abre o `BobsVI.bat` depois de atualizar, ele move sozinho `%LOCALAPPDATA%\Leonida`
  (caches e saves) para `%LOCALAPPDATA%\BobsVI`, `%APPDATA%\Leonida` (configurações do launcher) para
  `%APPDATA%\BobsVI` e o arquivo do menu F1 `d3d12\leonida-settings.txt` para `d3d12\bobsvi-settings.txt`. Nada é
  apagado, e o que já existir com o nome novo fica como está.
- Configurações com o nome antigo (`LEONIDA_*`, e também `VICTORY_*`) continuam valendo; o log diz de qual nome veio
  cada uma. Mods Lua que usam `leonida.` continuam funcionando, porque é a mesma tabela que `bobsvi.`.
- A primeira partida depois da troca prepara os shaders de novo, porque o executável mudou de nome
  (`bobsvi-runtime.exe`) e o driver guarda o cache por executável. Nesse PC de teste foram uns 30 minutos antes de
  abrir, e no mundo a imagem ficou preta ou cinza a 1 ou 2 fps por alguns minutos enquanto o resto compilava. Da
  segunda partida em diante volta ao normal.
- Quem usa o Smooth Motion da NVIDIA precisa criar o perfil na NVIDIA App de novo, agora para `bobsvi_sm.exe`.

## Problemas comuns

- **"link.exe not found" ao compilar:** falta o Visual Studio 2022 Build Tools com *Desenvolvimento para desktop com
  C++*. Instale e abra o `BobsVI.bat` de novo.
- **O jogo recompila shaders toda vez:** o launcher foi aberto como administrador. Abra com dois cliques normais.
- **Imagem esticada ou tudo muito lento num PC com duas placas** (por exemplo, vídeo integrado mais uma NVIDIA): em
  Settings, escreva em **Graphics card (-Adapter)** parte do nome da placa (por exemplo `3080`).
- **Travadinhas na primeira vez em um lugar novo:** os pipelines daquele lugar estão sendo criados. Na segunda vez
  isso não acontece.
- **Algo deu errado:** ligue *Log to a file* e veja o log mais novo em `%LOCALAPPDATA%\BobsVI\logs`.

Os problemas conhecidos do runtime (imagem, água, ray tracing) estão mais abaixo, em inglês.

## Créditos e licença

Derivado do [Leonida](https://github.com/ProjectLeonida/mandy) (ProjectLeonida/mandy) e dos projetos que ele cita
nos créditos abaixo; o código continua sendo deles também, só que com outro nome e com as mudanças descritas em
[docs/bobsvi.md](docs/bobsvi.md). Licença **GPL-3.0** ([LICENSE](LICENSE)), a mesma do original. Grand Theft Auto VI é marca da Rockstar Games
e da Take-Two Interactive; este projeto não tem ligação com elas.

---

<h1 align="center">
  <img src="assets/logo.svg" alt="BobsVI" width="160">
  <br>
  BobsVI (English)
</h1>

BobsVI is derived from [Leonida Continued](https://github.com/ProjectLeonida/mandy), and runs the Xbox Series version
of Grand Theft Auto VI on a Windows PC from your own copy. Since 2026-12-03 it carries its own name throughout: the
runtime `bobsvi-runtime.exe`, the crates `bobsvi-*`, the settings `BOBSVI_*` and the folders `BobsVI`. Settings under
the older names (`LEONIDA_*`, `VICTORY_*`) and Lua mods that use the `leonida` table still work, and the launcher
moves the older folders to the new ones the first time it starts. The console's CPU is x86-64 like a PC's, so the game's own code
is loaded and run natively; the console's system software is reimplemented, and its graphics programs are translated
for the PC's graphics card. The runtime in [`d3d12/`](d3d12/README.md) grew from
[VIctory](https://github.com/Marvisak/VIctory) and its forks.

**Everything on the way to playing is Rust:** the runtime (`bobsvi-runtime.exe`), the launcher with starting and building
(`bobsvi.exe`, `d3d12/apps/bobsvi`), the PC check and downloads (`d3d12/crates/bobsvi-setup`) and the button-prompt
movies (`d3d12/crates/bobsvi-glyphs`). The `.bat` and `.cmd` files only build and open `bobsvi.exe`; neither Python
nor PowerShell is needed. What changed from upstream, with the numbers of each change: [docs/bobsvi.md](docs/bobsvi.md).

> [!IMPORTANT]
> This repository **does not contain the game, keys or an executable**, and it does not explain how to get them.
> Nothing here decrypts or works around any protection. Everything it creates (translated shaders, caches and your
> saves) comes from your game and stays on your PC. Never share those files.

## Playing it

You need your own copy of the Xbox Series package 1.0.2.1, Windows 10 or 11 x64 with an AVX2 CPU and a Direct3D 12
card with shader model 6.6 and mesh shaders.

**Built for you:** [Releases](https://github.com/PedroB0bs/BobsVI/releases/latest) has a ZIP with the launcher and
the runtime, built by GitHub Actions from this source (`.github/workflows/release.yml`). Unzip it, run
`d3d12\Get-D3D12.cmd` on Windows 10 only, then `BobsVI.bat` → Settings → Game folder → PLAY. No Rust or Visual Studio
needed. It is built without DLSS, because NVIDIA's SDK library is linked into the runtime and a GPL program cannot be
handed out with it inside; build it yourself as below to have DLSS.

**Built on your PC** (with DLSS on NVIDIA RTX): [Rust](https://rustup.rs/) with Visual Studio 2022 Build Tools
(*Desktop development with C++*); `BobsVI.bat` offers to install both with winget when they are missing.

1. `git clone https://github.com/PedroB0bs/BobsVI` (or the source ZIP).
2. `Setup.bat`: builds the launcher the first time, checks this PC and installs what is missing, asking first.
3. NVIDIA: `d3d12\Get-NVIDIA-DLSS.cmd`. Windows 10: `d3d12\Get-D3D12.cmd`.
4. `BobsVI.bat`, Settings → Game folder, then PLAY. `BobsVI.bat play --help` lists the command-line options;
   `Launcher.bat` is the same launcher without BobsVI's profile.

The runtime's switches (`BOBSVI_*`) and the full key table are in [d3d12/README.md](d3d12/README.md).

## What this fork leaves out

The upstream repository also holds a shader-translation and asset-export build (`make_game.py`, Python), a second,
recompiled runtime (`runtime/`, C++) with its own launcher, research tools (`tools/`, Python), their tests and the
PowerShell start scripts. None of it is needed to play on the Direct3D 12 runtime, so this fork keeps `d3d12/` and
what it reads (`game/`, `mods/`, `profiles/`, `docs/`); the start scripts and the Python launcher are replaced by
`bobsvi`. Everything left out is in the upstream repository.

## Known problems

- **The frame rate**: 16 to 18 rendered frames a second at the default settings on an RTX 4060 Ti, 14 to 16 on a
  Radeon RX 6800 (measured upstream, Series X settings).
- **Button prompts do not switch while playing**: the game picks keyboard, PlayStation or Xbox prompts from what is
  connected when it starts (a pad wins over the keyboard) and keeps them; `BOBSVI_PROMPTS=keyboard|playstation|xbox`
  picks one ([docs/gameinput.md](docs/gameinput.md)). Switching them live is being worked on.
- **The picture**, reported and being worked on: one-frame flashes, and plants that flicker in and out (since
  2026-11-28 the runtime follows the game's sample mask, with which it fades between an object's levels of detail;
  before, both levels drew every pixel over each other. Whether that was the flicker is not confirmed yet). Fixed on
  2026-11-28: eyes that glowed white and wooden floors with an oily white sheen (reflections are held to half the
  room's light, `BOBSVI_REFLECT_MOST`); white specks all over rooms (the light of particles and dust is held to the
  light around, `BOBSVI_AMBIENT_ALPHA`); and the ghosting and blocky smears on camera turns, which were the game's
  own motion blur: it blurs by one frame's movement, so at this frame rate its smears were twice as long as at 30
  and broke into blocks. It is off by default; `--motion-blur` brings it back.
- **Ray-traced light is stood in for** (with ray tracing off, every ray of the game misses): its stand-in estimates
  the light that bounces from what is on screen. Rooms lit mostly by bounced light (Jason's house, most interiors)
  were nearly black from 2026-11-27 because that stand-in had stopped running; it runs again since 2026-11-28
  ([details](d3d12/docs/fork-ray-tracing.md)).
- **Water is darker** than on the console: the transmission-volumetrics programs are left out.
- **Ray tracing and frame generation together do not work** (a white picture at about 0.1 frames a second); the
  launcher leaves frame generation off with ray tracing.
- **A short stutter the first time a place is seen**, while its pipelines are made. The precompile at start makes
  only the pipelines earlier sessions drew with, so a first session, and the first drive into a new part of the
  map, stutter the most.
- **NVIDIA Smooth Motion** (`--smooth-motion`) is not the default: the one start made with it ended 2.4 s in.

## Credits

- Leonida (`ItsNotRexed/Leonida`, now private) by NotRexed and contributors: the original project, which this
  repository continues.
- [Leonida Continued](https://github.com/ProjectLeonida/mandy) (ProjectLeonida) and its contributors: the repository
  BobsVI was taken from, under whose name this code ran until 2026-12-03.
- The Direct3D 12 runtime is a tree of other people's work: [VIctory](https://github.com/Marvisak/VIctory) by
  Marvisak and its contributors (the loader, the runtime services, the Direct3D 12 back end and the shader
  recompiler), [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA),
  [avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX),
  [fxceless/victory-fork](https://github.com/fxceless/victory-fork), [DexNom/VIctory](https://github.com/DexNom/VIctory),
  [Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD), the cool_fox renderer, and more;
  [d3d12/README.md](d3d12/README.md#credits) lists them, and every commit taken from elsewhere names the commit and
  its author.
- Aki-Developer: `aki-gta6/aki-runtime` (GPL-3.0), a sister port shared with the project; what was taken from it is
  listed in [d3d12/README.md](d3d12/README.md) and each commit names the `aki-runtime` commit it is from.
- [Mesa](https://gitlab.freedesktop.org/mesa/mesa) (MIT): the GFX10 opcode names and resource-descriptor layout, and
  the ACO/RADV rules used as reference for 16-bit results and shader system registers.
- NVIDIA's DLSS and Streamline files are fetched from NVIDIA's own repositories by `d3d12\Get-NVIDIA-DLSS.cmd`, under
  NVIDIA's licences; this repository does not carry them.
- The upstream repository's other parts (left out here) credit [rpf9-explorer](https://github.com/breadbbbb/rpf9-explorer),
  [libHttpClient](https://github.com/microsoft/libHttpClient), [LLVM](https://llvm.org/) and
  [SPIRV-Tools](https://github.com/KhronosGroup/SPIRV-Tools).
- Logo: ["Grand Theft Auto VI" icon by SlyDevil](https://www.steamgriddb.com/icon/122618) on SteamGridDB.

Grand Theft Auto and all related names are trademarks of their owners. This project is not affiliated with or
endorsed by them.

## License

GPLv3 (or any later version). See [LICENSE](LICENSE). Third-party code keeps its own license.
