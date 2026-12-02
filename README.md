# WhatsApp Desktop Lite

Cliente desktop leve para Windows que mostra o **WhatsApp Web oficial** (`https://web.whatsapp.com`) numa janela própria.
Feito com **Tauri v2** sobre o **Microsoft Edge WebView2** que já vem no Windows, sem Electron e sem embutir um Chromium.

## Onde está o executável

```
C:\wpp\src-tauri\target\release\WhatsAppLite.exe
```

É um executável único e portátil: copie para onde quiser e rode. A única exigência é o WebView2 Runtime, que já vem instalado no Windows 10/11.

## Como compilar

Pré-requisitos: Rust (stable, MSVC), Visual Studio Build Tools (C++), Node.js.

```powershell
cd C:\wpp
npm install
npm run build        # = tauri build --no-bundle  → gera o .exe em src-tauri\target\release\
```

Para gerar também um instalador NSIS: `npx tauri build`.

## Comportamento

| Ação | Resultado |
|---|---|
| Botão **X** da janela | Esconde a janela; o app continua rodando na **bandeja do sistema** (ao lado do relógio) |
| Clique esquerdo no ícone da bandeja | Mostra ou esconde a janela |
| Menu da bandeja → **Abrir / Mostrar WhatsApp** | Restaura e foca a janela |
| Menu da bandeja → **Ocultar para bandeja** | Esconde a janela |
| Menu da bandeja → **Sair** | Encerra o aplicativo de verdade |
| Abrir o `.exe` de novo com o app já rodando | Traz a janela existente para frente, sem abrir outra (instância única) |

Outros detalhes:
- **Sessão persistente:** cookies, IndexedDB, LocalStorage e cache ficam salvos, então o QR Code só é pedido de novo se você desconectar.
- **Permissões:** notificações, microfone, câmera, área de transferência e autoplay são concedidos automaticamente, para notificações, áudios e chamadas funcionarem.
- **Downloads** vão direto para a sua pasta **Downloads**, sem diálogo. Se já existir um arquivo com o mesmo nome, o novo vira `nome (1).ext`. Arquivos que o WhatsApp abre em nova janela (documentos/PDF) também são baixados, e vários downloads seguidos não são bloqueados. Ao terminar, aparece por ~3,5 s um aviso no canto inferior esquerdo da janela com o nome do arquivo (clique para fechar antes).
- **Links externos** abrem no navegador padrão; só domínios `whatsapp.com`/`whatsapp.net` navegam dentro do app.
- **Economia em segundo plano:** com a janela oculta ou minimizada, a renderização é pausada (`IsVisible = false`, libera GPU/CPU) e o WebView2 é avisado para reduzir memória (`MemoryUsageTargetLevel = Low`). Enquanto o app continua em segundo plano, essa limpeza é repetida a cada 10 minutos, porque o WhatsApp Web cresce com horas de uso (medido: ~380 MB ao abrir, ~1,4 GB após horas). A página não é suspensa, então as notificações continuam chegando.
- **Binário enxuto:** ~2,7 MB, com só os recursos do Tauri que o app usa, sem plugin para abrir links (usa `ShellExecuteW` direto), cache HTTP em disco limitado a 32 MB e serviços de fundo do navegador desligados.
- Para testes, a variável de ambiente `WPP_BROWSER_ARGS` substitui os argumentos padrão do WebView2.
- O User-Agent é o de um Edge desktop, com a versão do WebView2 instalado.

## Limpar os dados da sessão (deslogar / resetar)

1. Feche o app pelo menu da bandeja → **Sair**.
2. Apague a pasta do perfil:

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\com.local.whatsapp-desktop-lite"
```

Na próxima abertura o WhatsApp Web vai pedir o QR Code novamente.

## Estrutura

```
C:\wpp
├── package.json            # Tauri CLI
├── ui/index.html           # placeholder exigido pelo Tauri (a janela carrega a URL remota)
├── assets/app-icon.png     # fonte do ícone
└── src-tauri/
    ├── tauri.conf.json
    ├── Cargo.toml
    ├── capabilities/        # nenhuma permissão IPC exposta à página remota
    ├── icons/               # icon.ico e PNGs gerados por `tauri icon`
    └── src/
        ├── main.rs          # app, single-instance, interceptação do X
        ├── tray.rs          # ícone e menu da bandeja
        └── webview.rs       # janela, User-Agent, perfil, permissões, downloads, memória
```
