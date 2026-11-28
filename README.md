# cgraph

![cgraphのスクリーンショット](./screenshot.jpeg)

> [!WARNING]
> **免責事項**
> このリポジトリは作者の個人的な開発用途のために作成したものであり、100% vibecoding によって開発されています。動作の正確性や今後の互換性は一切保証しません。自己責任でご利用ください。

C、C++、Rust、Go、JavaScript、TypeScript、Python、Swift、Kotlin のコードを読み解くためのローカルツールです。ブラウザでファイルや関数の依存関係をたどり、気になる箇所のソースを隣のペインで読めます。ターミナルからは、関数本体を省いた構造の一覧や、特定の関数の呼び出し関係を出力できます。

## インストールと起動

Rust の安定版ツールチェーンと C のビルド環境を用意し、リポジトリのルートで実行します。

```sh
cargo install --locked --path .
```

解析したいプロジェクトのルートに移動して起動します。

```sh
cgraph serve . --open
```

既定の URL は `http://127.0.0.1:3000` です。別のポートを使うには `--port 3001` を指定します。Web UI は実行ファイルに埋め込まれています。手元で動作を試す場合は `cgraph serve tests/fixtures/rust --open` を実行できます。

## ブラウザでコードを読む

1. **ファイルを開く**: ノード名をクリックすると、右ペインにソースが表示されます。ノード左の三角で階層を開閉し、検索欄からは関数名や型名で直接移動できます。
2. **関心のある部分に絞る**: ファイル・関数・型を選んで **Focus** を押します。**Depth** が `2` なら、起点から依存関係を入出両方向に最大 2 段たどります。エッジ種別のチェックで関係を絞り込めます。
3. **定義をたどる**: ソース上の下線付きの参照をクリックすると定義に移動し、グラフも追従します。宣言名をクリックすると対応するノードが選択されます。右ペインの **← / →** で移動履歴を往復し、**Open in** から Zed または Neovim で該当箇所を開けます。

- **Full graph** で全体表示に戻り、**Reset** で展開した階層をすべて閉じられます。
- グラフにフォーカスがある間は `←` / `→` で親子をたどり、`Space` で選択したノードを開閉できます。
- **Settings** から画面・コード欄のテーマ、フォント、文字サイズを設定できます。
- ソースを編集したあとにグラフと定義ジャンプを更新するには、`serve` を再起動してください。

## Zed から呼び出しグラフを開く

Zed のタスク機能から、カーソル位置の定義を選択した状態でブラウザを開くことができます。Zed のタスク環境から `cgraph`（および LSP モードを使う場合は各言語サーバー）が実行できる状態で、対象プロジェクトの `.zed/tasks.json` に次のタスクを追加します。

```json
[
  {
    "label": "Open cgraph",
    "command": "exec cgraph serve \"$ZED_WORKTREE_ROOT\" --resolver lsp --fallback-heuristic=false --graph-only --port 0 --open --focus-file \"$ZED_RELATIVE_FILE\" --focus-line \"$ZED_ROW\"",
    "use_new_terminal": false,
    "allow_concurrent_runs": true,
    "reveal": "no_focus",
    "save": "all"
  }
]
```

プロジェクト内のファイルを開き、コマンドパレットの **task: spawn** から **Open cgraph** を実行します。ノードを選び **Open in Zed** を押すと、Zed の該当行・列に移動します。プロジェクト全体のグラフを開く場合は `--focus-file` と `--focus-line` を省略します。

## ターミナルで使う

| 目的 | コマンド |
| --- | --- |
| 関数のシグネチャや型の構成を読む | `cgraph skeleton .` |
| 特定ディレクトリの Rust 定義を JSON で出力する | `cgraph skeleton . --target 'src/**' --lang rust --format json` |
| サンプルの `clamp` を起点に呼び出し関係を 2 段まで見る | `cgraph subgraph clamp tests/fixtures/c --depth 2 --direction both` |
| コーディングエージェント向けの CLI ガイドを表示する | `cgraph agent-guide` |

`subgraph` はシンボル名の部分一致や `Counter::add` のような修飾名を受け付けます。呼び出し元だけを見る場合は `--direction in`、呼び出し先だけを見る場合は `--direction out` を指定します。各コマンドのオプションは `cgraph <コマンド> --help` で確認できます。

## 対応言語

| 言語 | 対象の拡張子 | `skeleton --lang` |
| --- | --- | --- |
| C | `.c`, `.h` | `c` |
| C++ | `.C`, `.H`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.hxx`, `.ipp`, `.inl` | `cpp` |
| Rust | `.rs` | `rust` |
| Go | `.go` | `go` |
| JavaScript | `.js`, `.jsx`, `.mjs`, `.cjs` | `javascript` |
| TypeScript | `.ts`, `.tsx`, `.mts`, `.cts` | `typescript` |
| Python | `.py`, `.pyi` | `python` |
| Swift | `.swift` | `swift` |
| Kotlin | `.kt`, `.kts` | `kotlin` |

## 設定と依存解決

設定は以下の優先順位で読み込まれます（上が優先）。

1. CLI オプション
2. 解析対象ルートの `.cgraph.toml`
3. ユーザー設定ファイル（`$XDG_CONFIG_HOME/cgraph/config.toml` または `~/.config/cgraph/config.toml`）
4. 既定値

### 依存解決モード (`[resolver]`)

既定の依存解決は Tree-sitter ベースのヒューリスティックです。言語サーバーを起動せずに高速に動作します。呼び出し関係の解決に言語サーバー（Call Hierarchy 対応が必要）を使う場合は、`serve` または `subgraph` に `--resolver lsp` を指定するか、設定ファイルで指定します。

```toml
[resolver]
default = "heuristic"       # "heuristic" または "lsp"
fallback_heuristic = true   # LSP 失敗時にヒューリスティックへフォールバックするか
```

### 言語サーバー (`[lsp]`)

`--resolver lsp` 使用時は、以下のコマンドが `PATH` 上で実行可能である必要があります。コマンドや引数は設定ファイルの `[lsp]` セクションで上書きできます。

| 言語 | 既定のコマンド | `[lsp]` キー |
| --- | --- | --- |
| C / C++ | `clangd` | `cpp` |
| Rust | `rust-analyzer` | `rust` |
| Go | `gopls` | `go` |
| JavaScript / TypeScript | `typescript-language-server --stdio` | `typescript` |
| Python | `pyright-langserver --stdio` | `python` |
| Swift | `sourcekit-lsp` | `swift` |
| Kotlin | `kotlin-lsp --stdio` | `kotlin` |

環境に合わせて以下のオプションも設定できます。

```toml
[lsp]
rust = ["rust-analyzer"]
rust_exclude = ["target"]         # rust-analyzer の files.exclude に渡す相対パス配列
tsserver_path = ""                # TypeScript の tsserver.js パスを明示する場合に指定
startup_timeout_secs = 300        # サーバー起動・インデックス待機のタイムアウト（秒）
request_timeout_secs = 30         # 単一リクエストのタイムアウト（秒）
analysis_timeout_secs = 120       # Call Hierarchy 解析全体のタイムアウト（秒）
```

### エディタ連携 (`[editor]`)

ブラウザの **Open in** ボタンからのジャンプ先を設定できます。

```toml
[editor]
type = "zed"                      # "zed" または "neovim"
zed_ssh_host = ""                 # Zed Remote を使う場合の SSH ホスト（例: "user@host:2222"）
nvim_command = "nvim"             # Neovim の実行コマンド名またはパス
nvim_socket = ""                  # Neovim サーバーソケットを直接指定する場合のパス
nvim_socket_dirs = []             # ソケット自動探索ディレクトリ（未指定時は TMPDIR / XDG_RUNTIME_DIR / /tmp）
```

Neovim 連携では `nvim_socket` が未指定の場合、環境変数 `NVIM` を参照し、それも無ければ `nvim_socket_dirs`（未指定時は一時ディレクトリ）から最新のソケットを探索します。接続先が見つからない場合は、ブラウザ上にコピー用のコマンドを表示します。

## 開発向け情報

実装の概要と検証手順は [PROJECT.md](PROJECT.md) を参照してください。
