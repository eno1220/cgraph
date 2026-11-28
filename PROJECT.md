# cgraph 実装・設計ガイド

C、C++、Rust、Go、JavaScript、TypeScript、Python、Swift、Kotlin を解析し、CLI（`skeleton` / `subgraph` / `agent-guide`）と内蔵 Web UI（`serve`）を提供する単一バイナリの Rust ツール。この文書はコーディングエージェントが最小限のファイル探索で変更箇所を特定し、設計方針・不変条件を守って実装するための単一の地図。作業時の基本ルールとデザイン原則は [AGENTS.md](AGENTS.md) を参照。

## 変更箇所を探す

| 対象 | 入口とデータの流れ |
| --- | --- |
| CLI・設定 | `src/cli.rs` が引数を定義し、`src/main.rs` が処理を振り分ける。設定の優先順は CLI → プロジェクトの `.cgraph.toml` → ユーザー設定（`$XDG_CONFIG_HOME/cgraph/config.toml` または `~/.config/cgraph/config.toml`）→ 既定値。読み込みは `src/config.rs`。 |
| 構文解析・スケルトン | `src/parser/mod.rs` の `scan` が ignore ルールを適用し、拡張子で言語を選び、Tree-sitter で並列解析（`rayon`）する。共通走査は `src/parser/extractor.rs`、言語固有の抽出は同ディレクトリの各言語ファイル。中間表現は `FileSymbols`。`skeleton` はこれを `src/output/skeleton.rs` で整形し、JSON では定義の配列を返す。 |
| 依存・サブグラフ | `src/resolver/` が `FileSymbols` を `CodeGraph` に変換する。既定はヒューリスティック（`heuristic.rs`）。LSP（`lsp.rs`）を選ぶと、Call Hierarchy で解決した呼び出しと、言語ごとの解決元を返す。`src/output/subgraph.rs` は呼び出しエッジを指定深さ・方向に探索する。`agent-guide` の CLI 向け説明は `src/output/agent_guide.rs`。 |
| Web・エディタ | `src/server/mod.rs` が起動時に一度解析し、初回リクエスト時にリゾルバ別のグラフを生成・保持する。`src/server/api.rs` に `GET /api/resolver`、`GET /api/graph`、`GET /api/file`、`POST /api/open-editor`。`src/editor/` が Zed URI と Neovim のジャンプ・コピー用コマンドを扱う。 |
| UI | `web/app.js` が Cytoscape の階層表示、検索、ソース選択・定義ジャンプ・移動履歴・表示設定を管理し、`web/index.html` と `web/style.css` が操作部品と表示を定義する。依存 JS は `web/vendor/`。`build.rs` と `src/server/assets.rs` が `rust-embed` によるバイナリ埋め込みを支える。UI の変更を試すときは再ビルドしてサーバーを再起動する。 |

## 言語別の抽出と依存解決

`scan` の拡張子と `skeleton --lang` の対応は [README.md](README.md#対応言語) を参照。

| 言語 | 抽出と依存解決の要点 |
| --- | --- |
| 共通 (`extractor.rs`) | ファイルごとに `SymbolKind::Module` をルート生成し、型/ブロック内の定義に `parent` を設定する。関数・メソッドの `signature` は本体ブロック直前までを抽出する。 |
| JavaScript / TypeScript | `ecmascript.rs` を共有する。JSX は JavaScript 文法、TSX は専用文法で解析する。関数宣言、名前付きの関数値、クラス、メソッドと、TypeScript のインターフェース、列挙、型エイリアス、名前空間を抽出する。相対 import は拡張子省略、`index`、JS 拡張子で指定した TS ソースを扱い、両言語をまたぐ呼び出しを解決できる。 |
| Python | `python.rs` がクラス、関数、メソッド、`type` 宣言を抽出する。デコレータをシグネチャに含め、絶対 import と相対 import をファイルまたはパッケージに対応付ける。 |
| Swift | `swift.rs` がクラス、構造体、アクター、列挙、プロトコル、型エイリアス、関数、メソッドを抽出する。extension のメソッドは解析範囲に対応する型があればその子になる。 |
| Kotlin | `kotlin.rs` がパッケージ、クラス、インターフェース、列挙、object、型エイリアス、関数、メソッドを抽出する。import はパッケージ名とトップレベルの定義名で照合する。 |

- **ヒューリスティック解決**: 同一ファイル一致 → `imports` 一致 → リポジトリ全体での一意名一致 → 近傍ディレクトリ優先の順で解決し、`(from, to, kind)` の重複エッジを集約する。型参照や import などの依存は LSP モードでもヒューリスティックで解決する。
- **LSP 解決**: `src/config.rs` の既定コマンドとタイムアウト設定に基づき、`src/resolver/lsp.rs` が言語ごとに JSON-RPC 2.0 サーバーを起動して `prepareCallHierarchy` → `outgoingCalls` を問い合わせる。JS/TS は同じサーバーに送り JSX/TSX の LSP 言語 ID を使い分ける。LSP の解決結果が得られない場合は既定でヒューリスティックへフォールバックし、`--fallback-heuristic=false`（または `fallback_heuristic = false`）ではエラーを返す。

## 設計原則と不変条件

- **単一バイナリ・ビルド不要のフロントエンド**: `web/` は Node.js / npm の実行時・ビルド時依存を増やさず静的アセットのまま保ち、`rust-embed` でバイナリに内包する。ソースビューの構文ハイライトには同梱版 `highlight.js` を使う。
- **パイプラインとエラー境界**: 「探索 → 構文解析（`FileSymbols`）→ 依存解決（`CodeGraph`）→ 出力/配信」の型境界を維持し、将来的なファイル単位キャッシュ挿入を妨げない。エラーはドメイン層で `thiserror`、アプリケーション層で `anyhow` を使う。
- **モデルと座標系の契約**: `src/model/` は CLI JSON と Web API の共通型。ファイルパスは解析ルートからの相対パス。行は1始まり、`Span` の列は0始まりのバイト位置。エディタ API に渡す行・列は1始まり。
- **決定論的出力**: `SymbolId`、親子リンク、エッジ端点の整合性と、パス・定義位置に基づくソート順を保ち、`insta` スナップショットテストの再現性を壊さない。
- **SSH リモート・エディタ連携・セキュリティ**:
  - `cgraph serve` がリモート（SSH 先）で動き、手元のブラウザから閲覧される前提を保つ（ソース閲覧はブラウザ内で完結させる）。
  - Zed 連携は `zed://file/...` または `zed://ssh/<zed_ssh_host>/...` URI を生成し、ブラウザ側クリックでローカル Zed を開く。
  - Neovim 連携は `nvim_socket` → `$NVIM` → `nvim_socket_dirs`（未指定時は一時ディレクトリ）の順でソケットを解決し、`list2str([...])` エンコードで Ex 構文/キー記法インジェクションを防ぐ。ソケット未発見時はエラーにせずコピー用コマンドを返す。
  - `/api/file`、`/api/open-editor`、エディタ連携は `cap-std` 等で解析ルート内のファイルに厳密限定し、パストラバーサルを許さない。
- **UI と `agent-guide` の制約**:
  - グラフの Focus は `web/neighborhood.js` で有効エッジを入出両方向に探索する。ファイル起点はファイル単位で範囲を決め、それ以外はシンボル単位で探索して表示時にファイル枠にまとめる。
  - 定義ジャンプは `GET /api/file?references=true` の UTF-16 オフセット範囲を使う。解析後に編集されたファイルにはジャンプ位置を返さない。
  - `agent-guide` はエージェントが `--help` を繰り返さず最短で操作できるよう 300〜400 トークン以内の圧縮仕様に保つ。

## 検証

```sh
cargo fmt -- --check
cargo check --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
node --test tests/initial_selection_test.mjs
cargo run -- serve tests/fixtures --port 0
```

`tests/parser_test.rs` は9言語の Text・JSON スナップショット、`tests/resolver_test.rs` は依存解決と LSP モック（`python3` が必要）、`tests/cli_test.rs` は探索深さ・方向を確認する。HTTP API のテストは `src/server/mod.rs`。UI 変更は起動ログの URL を開き、影響する操作を確認する。
