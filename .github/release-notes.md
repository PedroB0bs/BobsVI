**Pronto para jogar, sem Rust e sem Visual Studio.**

1. Baixe o `BobsVI-...-windows-x64.zip` abaixo e extraia numa pasta (por exemplo `C:\BobsVI`).
2. **Só no Windows 10:** dê dois cliques em `d3d12\Get-D3D12.cmd`. Ele baixa da Microsoft o Direct3D 12 novo
   (cerca de 22 MB).
3. Dê dois cliques em **`BobsVI.bat`**, como usuário normal e não como administrador. Em **Settings**, escolha em
   **Game folder** a pasta da sua cópia do jogo (a que tem o `game_scarlett_master.exe`, versão 1.0.2.1). Depois
   clique em **PLAY**.

Na primeira partida os shaders do jogo são traduzidos para um cache no seu PC, o que leva alguns minutos, e no
começo do jogo a imagem pode ficar preta ou cinza e bem lenta por alguns minutos enquanto a placa de vídeo compila o
que falta. Isso é só na primeira vez: das próximas o jogo abre em segundos e já com imagem.

- **DLSS não vem neste download:** a biblioteca da NVIDIA fica dentro do executável, e um programa GPL não pode ser
  distribuído com ela. Sem DLSS, no perfil Series S a imagem do jogo (720p) é esticada até a tela; no Series X o jogo
  usa o próprio upscaler (FidelityFX), mais nítido e mais pesado. O FSR 3 Frame Generation funciona normalmente
  (README, passo 5). Para ter DLSS,
  instale o Rust e as ferramentas C++ do Visual Studio (`Setup.bat` depois de apagar o `PREBUILT.txt`) e rode
  `BobsVI.bat get-dlss` e depois `BobsVI.bat build --profile play`.
- O ZIP **não contém o jogo**, nem chaves, nem nada tirado dele: você precisa da sua própria cópia.
- Licença GPL-3.0. O código-fonte desta versão está no link "Source code" abaixo. Derivado do Leonida
  (ProjectLeonida/mandy) e dos projetos creditados no README.

---

**Ready to play, no Rust or Visual Studio needed.** Unzip, run `d3d12\Get-D3D12.cmd` on Windows 10 only, then
`BobsVI.bat` → Settings → Game folder → PLAY. Built without DLSS: NVIDIA's SDK cannot ship inside a GPL program.
Build it yourself after `BobsVI.bat get-dlss` to have it. The ZIP holds nothing of the game.
