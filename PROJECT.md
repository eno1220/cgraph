# cgraph の実装ガイド

C、C++、Rust、Go、JavaScript、TypeScript、Python、Swift、Kotlin のコードを解析する個人利用向け Rust CLI。構造と呼び出し関係を CLI または内蔵 Web UI で確認できる。この文書は現行実装の地図。作業指示は [AGENTS.md](AGENTS.md)、初期仕様は [SPEC.md](SPEC.md) を参照。

## 変更箇所を探す

| 対象 | 入口とデータの流れ |
| --- | --- |
| CLI・設定 | `src/cli.rs` が引数を定義し、`src/main.rs` が処理を振り分ける。設定の優先順は CLI → プロジェクトの `.cgraph.toml` → ユーザー設定 → 既定値。読み込みは `src/config.rs`。 |
| 構文解析・スケルトン | `src/parser/mod.rs` の `scan` が ignore ルールを適用し、拡張子で言語を選び、Tree-sitter で並列解析する。共通走査は `src/parser/extractor.rs`、言語固有の抽出は同ディレクトリの各言語ファイル。中間表現は `FileSymbols`。 `skeleton` はこれを `src/output/skeleton.rs` で整形し、JSON では定義の配列を返す。 |
| 依存・サブグラフ | `src/resolver/` が `FileSymbols` を `CodeGraph` に変換する。既定はヒューリスティック。LSP を選ぶと、Call Hierarchy で解決した呼び出しと、言語ごとの解決元を返す。LSP の解決結果が得られない場合は既定でヒューリスティックへフォールバックする。 `src/output/subgraph.rs` は呼び出しエッジを指定深さ・方向に探索する。 `agent-guide` の CLI 向け説明は `src/output/agent_guide.rs`。 |
| Web・エディタ | `src/server/mod.rs` が起動時に一度解析し、初回リクエスト時にリゾルバ別のグラフを生成・保持する。 `src/server/api.rs` に `GET /api/graph`、`GET /api/file`、`POST /api/open-editor`。 `src/editor/` が Zed URI と Neovim のジャンプ・コピー用コマンドを扱う。 |
| UI | `web/app.js` が Cytoscape の階層表示、検索、ソース選択・定義ジャンプ・移動履歴・表示設定を管理し、`web/index.html` と `web/style.css` が操作部品と表示を定義する。依存 JS は `web/vendor/`。 `build.rs` と `src/server/assets.rs` がバイナリへの埋め込みを支える。UI の変更を試すときは再ビルドしてサーバーを再起動する。 |

## 言語別の抽出

`scan` の拡張子と `skeleton --lang` の対応は [README.md](README.md#対応言語) を参照。

| 言語 | 抽出と依存解決 |
| --- | --- |
| JavaScript / TypeScript | `ecmascript.rs` を共有する。JSX は JavaScript 文法、TSX は専用文法で解析する。関数宣言、名前付きの関数値、クラス、メソッドと、TypeScript のインターフェース、列挙、型エイリアス、名前空間を抽出する。相対 import は拡張子省略、`index`、JavaScript 拡張子で指定した TypeScript ソースを扱う。両言語をまたぐ呼び出しを解決できる。 |
| Python | `python.rs` がクラス、関数、メソッド、`type` 宣言を抽出する。デコレータをシグネチャに含め、絶対 import と相対 import をファイルまたはパッケージに対応付ける。 |
| Swift | `swift.rs` がクラス、構造体、アクター、列挙、プロトコル、型エイリアス、関数、メソッドを抽出する。extension のメソッドは解析範囲に対応する型があればその子になる。 |
| Kotlin | `kotlin.rs` がパッケージ、クラス、インターフェース、列挙、object、型エイリアス、関数、メソッドを抽出する。import はパッケージ名とトップレベルの定義名で照合する。 |

`src/config.rs` に既定の LSP コマンドがあり、`src/resolver/lsp.rs` が言語ごとにサーバーを選ぶ。JavaScript と TypeScript は同じサーバーに送り、JSX と TSX の LSP 言語 ID を使い分ける。ソースビューの構文ハイライトには既存の同梱版 Highlight.js を使う。

## 変更時の前提

- `src/model/` は CLI JSON と Web API の共通型。ファイルパスは解析ルートからの相対パス。行は1始まり、`Span` の列は0始まりのバイト位置。エディタ API に渡す行・列は1始まり。
- グラフの Focus は `web/neighborhood.js` で有効なエッジを入出両方向に探索する。ファイル起点ではファイル単位で範囲を決め、範囲内の階層を展開できる。それ以外はシンボル単位で探索し、表示時にファイルごとの枠にまとめる。
- 定義ジャンプは `GET /api/file?references=true` の参照・宣言範囲を使う。範囲は返却テキスト内の UTF-16 オフセット。解析後に編集されたファイルにはジャンプ位置を返さない。
- シンボル ID、親子リンク、エッジ端点の整合性と、パス・定義位置に基づく出力順を保つ。ソース取得とエディタ連携はルート内のファイルに限定する。

## 検証

```sh
cargo fmt -- --check
cargo check --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
node --test tests/initial_selection_test.mjs
cargo run -- serve tests/fixtures --port 0
```

`tests/parser_test.rs` は9言語の Text・JSON スナップショット、`tests/resolver_test.rs` は新規言語と JavaScript / TypeScript 混在時の依存解決、および LSP モック（`python3` が必要）、`tests/cli_test.rs` は探索深さ・方向を確認する。HTTP API のテストは `src/server/mod.rs`。UI 変更は起動ログの URL を開き、影響する操作を確認する。
