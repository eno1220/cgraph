# プロジェクト仕様書: `cgraph` (Codebase Graph & Skeleton CLI)

## 1. プロジェクト概要と設計原則

### 1.1 目的
C, C++, Rust, Go で記述されたリポジトリを高速に解析し、以下の2つの価値を提供する単一バイナリのCLIツールを Rust で実装する。
1. **人間向けのインタラクティブ可視化:** 内蔵Webサーバーを起動し、モジュール・型・関数レベルの依存関係および呼び出し関係を階層的に展開・集約できるグラフUIと、ソースコード閲覧・エディタジャンプ機能を提供する。
2. **LLMエージェント向けのコンテキスト圧縮:** コードベース全体の構造（プロトタイプ・型定義のみのスケルトン）および特定シンボル周辺の呼び出し関係（近傍サブグラフ）を最小限のトークンで出力するCLIサブコマンドを提供する。

### 1.2 エージェントによる保守・テスト容易性のための設計原則
- **単一バイナリ完結:** フロントエンドのHTML/JS/CSSアセットは `rust-embed` を用いて実行バイナリに埋め込み、配布・実行時に外部ファイルへのパス依存を持たせない。
- **厳格な型境界とパイプライン分離:** 「ファイル探索 → 構文解析（シンボル抽出） → 依存解決（Resolver） → グラフ構築 → 出力/配信」の各段階を明確なRustの型とトレイトで分離する。現時点ではキャッシュ機構を実装しないが、将来的にファイル単位の差分キャッシュを挿入できるよう、ファイル単位の抽出結果（`FileSymbols`）を独立した中間データ構造として定義する。
- **決定論的出力とスナップショットテスト:** グラフのノードIDや出力順序は常にファイルパスおよび定義位置でソートして決定論的に保ち、`insta` クレートを用いたスナップショットテストで回帰検証を容易にする。

---

## 2. 技術スタックとクレート選定

### 2.1 Rust バックエンド (`Cargo.toml`)
- **CLI引数解析:** `clap` (`derive` feature)
- **設定ファイル:** `serde`, `toml` (`.cgraph.toml` の読み込み用)
- **ファイル探索:** `ignore` (`.gitignore` を尊重した高速ファイル走査)
- **並列処理:** `rayon` (ファイル単位の並列パース)
- **構文解析:** `tree-sitter`, `tree-sitter-c`, `tree-sitter-cpp`, `tree-sitter-rust`, `tree-sitter-go`
- **グラフ構造:** 独自の隣接リスト構造 `CodeGraph`（JSONシリアライズと階層構造の扱いが容易なため）
- **Webサーバー:** `axum`, `tokio` (`rt-multi`, `macros`, `process`, `io-util`, `net`), `tower-http` (`cors`, `trace`)
- **アセット埋め込み:** `rust-embed`, `mime_guess`
- **シリアライズ:** `serde_json`
- **エラーハンドリング:** `anyhow` (アプリケーション層), `thiserror` (ライブラリ・ドメインエラー層)
- **テスト:** `insta` (スナップショットテスト), `tempfile`

### 2.2 フロントエンド（埋め込みWeb UI）
ビルドツールチェーン（Node.js / npm）への実行時依存を避けるため、フロントエンドはビルド不要な単一HTML + Vanilla JS (ES Modules) + CSS、または事前ビルド済みの静的アセットとして `web/` ディレクトリに配置し、`rust-embed` でバイナリに内包する。
- **グラフライブラリ:** `Cytoscape.js` + `cytoscape-dagre` または `cytoscape-fcose`（Compound Nodes＝親子関係を持つ複合ノードの展開・折り畳みと階層レイアウトを標準サポートしているため最適）
- **シンタックスハイライト:** `highlight.js` (軽量バンドル版)

---

## 3. ディレクトリ構成

```text
cgraph/
├── Cargo.toml
├── SPEC.md
├── src/
│   ├── main.rs                 # エントリポイント、CLIディスパッチ
│   ├── cli.rs                  # clap によるサブコマンド・オプション定義
│   ├── config.rs               # .cgraph.toml の読み込みとデフォルト設定マージ
│   ├── error.rs                # 共通エラー型定義
│   ├── model/
│   │   ├── mod.rs
│   │   ├── symbol.rs           # SymbolId, SymbolKind, Span, SymbolDef, Reference
│   │   └── graph.rs            # CodeGraph, Edge, EdgeKind, SubgraphQuery
│   ├── parser/
│   │   ├── mod.rs              # 言語判定と並列パースオーケストレータ
│   │   ├── extractor.rs        # LanguageExtractor トレイト定義
│   │   ├── c.rs                # C言語用 tree-sitter クエリ・抽出ロジック
│   │   ├── cpp.rs              # C++用 tree-sitter クエリ・抽出ロジック
│   │   ├── rust.rs             # Rust用 tree-sitter クエリ・抽出ロジック
│   │   └── go.rs               # Go用 tree-sitter クエリ・抽出ロジック
│   ├── resolver/
│   │   ├── mod.rs              # DependencyResolver トレイト定義とファクトリ
│   │   ├── heuristic.rs        # Mode A: tree-sitter 抽出情報に基づく高速近似解決
│   │   └── lsp.rs              # Mode B: LSP (rust-analyzer, clangd, gopls) 連携解決
│   ├── output/
│   │   ├── mod.rs
│   │   ├── skeleton.rs         # スケルトンコード生成 (Text / JSON)
│   │   ├── subgraph.rs         # 近傍サブグラフ抽出・整形 (Text / JSON)
│   │   └── agent_guide.rs      # エージェント向け簡潔コマンドガイド生成
│   ├── editor/
│   │   ├── mod.rs              # 外部エディタ連携インターフェース
│   │   ├── zed.rs              # Zed URI生成・起動処理
│   │   └── neovim.rs           # Neovim RPC / --server ソケットジャンプ処理
│   └── server/
│       ├── mod.rs              # Axum サーバー起動・ルーティング
│       ├── api.rs              # /api/graph, /api/file, /api/open-editor ハンドラ
│       └── assets.rs           # rust-embed による静的ファイル配信
├── web/
│   ├── index.html              # 2ペインUI (左: グラフキャンバス / 右: コードビューア)
│   ├── app.js                  # Cytoscape.js 制御、階層展開/集約、フィルタ、API通信
│   └── style.css               # ダークテーマ基調のレイアウト定義
└── tests/
    ├── fixtures/               # C, C++, Rust, Go のサンプルミニプロジェクト
    ├── parser_test.rs          # シンボル・スケルトン抽出のスナップショットテスト
    ├── resolver_test.rs        # ヒューリスティック解決・LSPモック解決テスト
    └── cli_test.rs             # サブコマンド出力の統合テスト
```

---

## 4. コアドメインモデル（中間表現スキーマ）

`src/model/` に以下のデータ構造を定義する。すべての構造体は `Serialize`, `Deserialize`, `Debug`, `Clone` を実装すること。

```rust
/// リポジトリ内で一意なシンボル識別子
/// フォーマット例: "<relative_path>::<qualified_name>#<start_line>"
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SymbolId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    C,
    Cpp,
    Rust,
    Go,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Module,     // ファイル、Rust mod、Go package、C++ namespace
    Struct,
    Class,
    Enum,
    Trait,      // Rust trait, Go interface
    Function,   // フリー関数
    Method,     // struct/class/trait に紐づくメソッド
    TypeAlias,  // typedef, using, type alias
    Macro,      // C/C++ #define マクロ関数・定数、Rust macro_rules!
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start_line: usize,   // 1-indexed
    pub start_col: usize,    // 0-indexed
    pub end_line: usize,
    pub end_col: usize,
    pub start_byte: usize,
    pub end_byte: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolDef {
    pub id: SymbolId,
    pub name: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub language: Language,
    pub file_path: String,          // リポジトリルートからの相対パス
    pub span: Span,
    pub signature: String,          // 関数プロトタイプ、または型定義ヘッダ（ボディ除外）
    pub doc_comment: Option<String>,
    pub parent: Option<SymbolId>,   // 所属するモジュール・構造体・トレイトのID（階層集約用）
    pub children: Vec<SymbolId>,    // 内包する子シンボルのID一覧
}

/// パース時に抽出される未解決の参照情報（Mode A ヒューリスティック解決用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawReference {
    pub from_symbol: SymbolId,
    pub target_name: String,        // 呼び出し関数名、型名、インクルードパス等
    pub kind: EdgeKind,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSymbols {
    pub file_path: String,
    pub language: Language,
    pub imports: Vec<String>,       // #include, use, import のパス文字列
    pub symbols: Vec<SymbolDef>,
    pub references: Vec<RawReference>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Calls,          // 関数・メソッド呼び出し
    UsesType,       // 引数・戻り値・フィールドでの型利用
    Implements,     // trait実装、class継承
    Imports,        // モジュール・ファイル間の依存
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: SymbolId,
    pub to: SymbolId,
    pub kind: EdgeKind,
    pub confidence: f32,            // 1.0 = LSP確定 / 同一スコープ確定, 0.5〜0.8 = ヒューリスティック推定
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeGraph {
    pub root_path: String,
    pub nodes: Vec<SymbolDef>,
    pub edges: Vec<Edge>,
}
```

---

## 5. 解析エンジン設計（ハイブリッド・リゾルバ）

### 5.1 言語別 `tree-sitter` 抽出仕様 (`src/parser/`)
各言語の `LanguageExtractor` 実装は、ファイル単位で AST を走査し、`FileSymbols` を返す。
1. **ルートモジュール生成:** 各ファイルにつき1つの `SymbolKind::Module` ノード（ファイルパスベース）を生成し、トップレベル定義の `parent` とする。
2. **階層関係の構築:** `struct` / `class` / `enum` / `trait` / `impl` ブロック内に定義されたメソッドや関連関数は、その型（または対象型）を `parent` に設定する。
3. **シグネチャ（スケルトン）抽出:** 関数・メソッドについては、本体ブロック（`compound_statement` / `block`）の開始直前までのソーステキストを抽出し、`signature` に格納する。

| 言語 | 抽出対象 AST ノード例 | 補足ルール |
| :--- | :--- | :--- |
| **C** | `function_definition`, `declaration` (関数プロトタイプ), `struct_specifier`, `enum_specifier`, `type_definition`, `preproc_include`, `call_expression` | `.h` と `.c` に同名関数がある場合、定義側を優先しつつ宣言とも関連付ける |
| **C++** | Cの要素 + `class_specifier`, `namespace_definition`, `template_declaration`, `base_class_clause` | `namespace` と `class` のネストを `qualified_name` (`ns::Class::method`) に反映 |
| **Rust** | `function_item`, `struct_item`, `enum_item`, `trait_item`, `impl_item`, `mod_item`, `type_item`, `use_declaration`, `call_expression`, `macro_invocation` | `impl Trait for Type` は `Type` と `Trait` 間に `EdgeKind::Implements` を生成 |
| **Go** | `function_declaration`, `method_declaration`, `type_spec` (`struct_type`, `interface_type`), `import_spec`, `call_expression`, `selector_expression` | レシーバ型 `(r *Receiver)` を解析し、該当 `Struct` の `Method` として `parent` を紐付け |

### 5.2 Mode A: `HeuristicResolver`（デフォルト）
外部ツールに依存せず、単一バイナリ内で完結する高速解決器。
- **解決優先順位:**
  1. 同一ファイル内のローカルスコープ定義（関数・型）への完全一致（`confidence = 0.95`）
  2. 当該ファイルの `imports` に含まれるモジュールパスと一致する他ファイルの公開シンボル（`confidence = 0.80`）
  3. リポジトリ全体での一意なシンボル名一致（`confidence = 0.65`）
  4. 同名シンボルが複数存在する場合は、ディレクトリ距離が近いものを優先してエッジを張る（`confidence = 0.50`）
- **重複排除:** 同一の `(from, to, kind)` ペアの重複エッジは集約する。

### 5.3 Mode B: `LspResolver`（オプション）
設定またはCLIフラグ `--resolver lsp` 指定時に動作する精密解決器。
- **対応言語サーバー（デフォルトコマンド）:**
  - Rust: `rust-analyzer`
  - C / C++: `clangd`
  - Go: `gopls`
- **動作フロー:**
  1. まず `tree-sitter` で全ファイルの `SymbolDef`（ノード一覧と位置 `Span`）を抽出する。
  2. 対象言語のLSPプロセスを子プロセスとして起動し、標準入出力（JSON-RPC 2.0 `Content-Length` ヘッダ形式）で `initialize` → `initialized` ハンドシェイクを実行する。
  3. 抽出した関数・メソッドノードに対し、`textDocument/prepareCallHierarchy` を送信し、返却された `CallHierarchyItem` に対して `callHierarchy/outgoingCalls` を実行する。
  4. 解決された呼び出し先URIとRangeを `CodeGraph` 上の `SymbolId` にマッピングし、`confidence = 1.0` の `EdgeKind::Calls` を生成する。
  5. LSPサーバーが失敗した場合は、既定で該当する呼び出しをヒューリスティックで解決し、成功したサーバーの結果と合わせて返す。`--fallback-heuristic=false` は失敗時にエラーを返す。

---

## 6. CLI仕様およびLLMエージェント連携インターフェース

### 6.1 サブコマンド体系 (`src/cli.rs`)

1. **`cgraph serve [PATH]`**
   - リポジトリを解析し、内蔵Webサーバーを起動する。
   - オプション:
     - `--host <ADDR>` (デフォルト: `127.0.0.1`、SSHポートフォワード対応)
     - `--port <PORT>` (デフォルト: `3000`)
     - `--resolver <heuristic|lsp>` (デフォルト: `heuristic`)
     - `--open` (ローカル環境でデフォルトブラウザを開く)

2. **`cgraph skeleton [PATH]`**
   - 関数本体を削ぎ落としたプロトタイプ・構造体・enum・trait・モジュール定義のみを出力する（エージェントの初期コンテキスト把握用）。
   - オプション:
     - `--target <PATH_OR_GLOB>` (特定のファイルやディレクトリに絞り込み)
     - `--lang <c|cpp|rust|go>` (言語フィルタ)
     - `--format <text|json>` (デフォルト: `text`)
     - `--no-comments` (ドキュメントコメントを除外してさらにトークンを削減)

3. **`cgraph subgraph <SYMBOL_QUERY> [PATH]`**
   - 指定したシンボル名（部分一致または `qualified_name`）を起点に、呼び出し元（Caller）および呼び出し先（Callee）の依存サブグラフを抽出する。
   - オプション:
     - `--depth <N>` (探索深度、デフォルト: `2`)
     - `--direction <in|out|both>` (デフォルト: `both`)
     - `--format <text|json>` (デフォルト: `text`)
     - `--resolver <heuristic|lsp>`

4. **`cgraph agent-guide`**
   - LLMエージェント（Codex, Claude Code, Gemini CLI等）が `--help` を何度も叩くことなく、本ツールの目的と最適なコマンド呼び出しパターンを即座に理解するための**圧縮されたマークダウン仕様**を標準出力に返す。
   - 出力内容に含めるべき要素（合計300〜400トークン以内に収めること）:
     - ツールの役割（生ファイルを読む前に構造と依存を把握しトークンを節約するツールであること）
     - 推奨ワークフロー（1. `skeleton` で全体構造把握 → 2. `subgraph` で対象関数の前後関係特定 → 3. 必要な行範囲のみファイル閲覧）
     - 各コマンドの最短実行例とJSONスキーマ概要

### 6.2 設定ファイル (`.cgraph.toml`)
リポジトリルートまたは `~/.config/cgraph/config.toml` から読み込む。CLI引数が最優先される。

```toml
[resolver]
default = "heuristic" # "heuristic" | "lsp"
fallback_heuristic = true

[lsp]
rust = ["rust-analyzer"]
cpp = ["clangd", "--background-index=false"]
go = ["gopls"]

[editor]
type = "zed" # "zed" | "neovim"
# Zed用: SSH経由で開く場合のホスト名（空文字の場合はローカル zed://file/... を使用）
zed_ssh_host = ""
# Neovim用: --listen で起動しているソケットパス（空文字の場合は環境変数 NVIM を自動検出）
nvim_socket = ""
```

---

## 7. Webサーバー & インタラクティブグラフUI仕様

### 7.1 HTTP API エンドポイント (`src/server/api.rs`)
- `GET /api/graph`
  - クエリパラメータ: `?resolver=heuristic|lsp`
  - レスポンス: `CodeGraph` の JSON（`nodes` と `edges`）
- `GET /api/file`
  - クエリパラメータ: `?path=<relative_path>&start=<line>&end=<line>`
  - レスポンス: 指定ファイルのテキスト内容と総行数（パストラバーサル防止のため、リポジトリルート配下であることを厳密に検証すること）
- `POST /api/open-editor`
  - リクエストボディ: `{ "path": "src/main.rs", "line": 42, "col": 1, "editor": "zed" | "neovim" }`
  - レスポンス: `{ "status": "ok", "uri": "zed://file/..." }`（Zedの場合はクライアント側で開けるURIも返却しつつサーバー側またはクライアント側で起動、Neovimの場合はサーバー側でRPC/コマンド実行）

### 7.2 フロントエンドUI機能 (`web/`)
1. **階層集約・展開（Compound Nodes）:**
   - 初期状態では `SymbolKind::Module`（ファイル/モジュール単位）のみを表示し、内部の子シンボル（Struct, Function等）は集約（Collapsed）状態にする。このとき、子ノード間のエッジは親モジュール間の集約エッジとして描画する。
   - モジュールまたは構造体ノードをダブルクリック（または選択して「展開」ボタン押下）すると、その内部の子ノードが展開され、関数・メソッドレベルの呼び出しエッジが表示される。再クリックで再集約できる。
2. **フィルタリングと検索:**
   - シンボル名インクリメンタル検索（該当ノードへズーム＆ハイライト）。
   - エッジ種別トグル（`Calls`, `UsesType`, `Implements`, `Imports` の表示切替）。
   - 選択ノードの「呼び出し元のみ / 呼び出し先のみ」ハイライトモード。
3. **内蔵コードビューア（右ペイン）:**
   - グラフ上の任意のノードをシングルクリックすると、右ペインに該当ファイルのソースコード（シンタックスハイライト付き）が表示され、該当シンボルの `start_line` 〜 `end_line` が自動スクロール＆ハイライトされる。
   - SSH先のLinuxで `cgraph serve` を動かし、手元のMacのブラウザで閲覧している場合でも、完全にブラウザ内でソースコードが読めること。
4. **表示設定:**
   - ライトモードとダークモードを選択できる。選択はブラウザに保存する。
   - ペイン間の仕切りをドラッグしてグラフとソースの表示領域を調整できる。

---

## 8. 外部エディタ連携仕様 (`src/editor/`)

Web UIのコードビューアヘッダに「Open in」ボタンを配置し、メニューから Zed または Neovim を選べるようにする。

1. **Zed 連携 (`src/editor/zed.rs`):**
   - リポジトリの絶対パスと対象ファイルの相対パス・行番号からURIを構築する。
   - `zed_ssh_host` が未設定の場合: `zed://file/<abs_path>:<line>:<col>`
   - `zed_ssh_host` が設定されている場合（SSH先解析時）: `zed://ssh/<zed_ssh_host>/<abs_path>:<line>:<col>`
   - フロントエンド側でこのURIへのリンククリック（または `window.location.href`）を発火させることで、**SSH先のLinux上でWebサーバーが動いていても、手元のMacのブラウザから手元のMacのZedへ直接ジャンプできる**ようにする。

2. **Neovim 連携 (`src/editor/neovim.rs`):**
   - サーバー側（LinuxまたはMacの実行環境）で稼働中のNeovimインスタンスへファイルオープンコマンドを送信する。
   - ソケット解決順: 設定ファイルの `nvim_socket` → 環境変数 `$NVIM` → `/tmp/nvim*.sock` の最新ソケット探索。
   - 実行コマンド: `nvim --server <socket_path> --remote-send "<C-\><C-n>:e +<line> <abs_path><CR>"`
   - ソケットが見つからない場合は、エラーとせず「コピー用コマンド（`nvim +<line> <path>`）」をAPIレスポンスで返し、UI上でトースト通知する。

---

## 9. テスト戦略と検証基準

エージェントが実装の正当性を自己検証できるよう、以下のテストを必ず実装すること。

1. **パーサ＆スケルトン抽出スナップショットテスト (`tests/parser_test.rs`):**
   - `tests/fixtures/` 配下に C, C++, Rust, Go の小規模サンプルコード（各30〜50行程度、構造体・トレイト/インターフェース・メソッド・関数呼び出し・インポートを含む）を配置する。
   - 各フィクスチャに対して `cgraph skeleton`（Text / JSON）を実行し、`insta::assert_snapshot!` で出力を検証する。
2. **ヒューリスティックリゾルバ単体テスト (`tests/resolver_test.rs`):**
   - ファイルAの関数 `foo()` がファイルBの構造体メソッド `Bar::baz()` を呼び出すケースで、`CodeGraph` に適切な `EdgeKind::Calls` が生成されることをアサートする。
3. **LSPリゾルバ モックテスト (`tests/resolver_test.rs`):**
   - `LspResolver` のJSON-RPC通信部分を抽象化（またはモックスクリプトをLSPコマンドとして指定）し、`initialize` → `prepareCallHierarchy` → `outgoingCalls` のシーケンスとレスポンスパースが正しく `Edge` に変換されることをテストする。
4. **サブグラフ抽出テスト (`tests/cli_test.rs`):**
   - 深さ `--depth 1` と `--depth 2`、方向 `--direction in` / `out` によって返却されるノード集合が正確であることを検証する。

---

## 10. 段階的実装ロードマップ

実装は以下のフェーズ順に進め、各フェーズ完了時に `cargo check`, `cargo test`, `cargo clippy -- -D warnings` がすべてパスすることを確認してから次のフェーズへ進むこと。

- **Phase 1: プロジェクト基盤とデータモデル**
  - `Cargo.toml` 作成、ディレクトリ構成構築、`src/model/` と `src/config.rs` の実装。
- **Phase 2: `tree-sitter` パーサとスケルトン出力**
  - C, C++, Rust, Go の `LanguageExtractor` 実装、`cgraph skeleton` サブコマンド実装、`tests/fixtures/` によるスナップショットテスト作成。
- **Phase 3: ハイブリッド依存解決とサブグラフ・ガイド出力**
  - `HeuristicResolver` および `LspResolver` の実装、`cgraph subgraph` および `cgraph agent-guide` サブコマンド実装、リゾルバテスト作成。
- **Phase 4: 内蔵Webサーバーとエディタ連携API**
  - `axum` による `/api/graph`, `/api/file`, `/api/open-editor` 実装、`src/editor/`（Zed URI生成・Neovimソケット通信）実装、`rust-embed` 設定。
- **Phase 5: インタラクティブWeb UIの実装**
  - `web/index.html`, `web/app.js`, `web/style.css` の実装。Cytoscape.js によるCompound Nodeの集約・展開機能、エッジフィルタ、内蔵シンタックスハイライトビューア、Zed/Neovimジャンプボタンの統合。
