import json
import re
import sys

source = sys.stdin.buffer
sink = sys.stdout.buffer
opened = {}
expected_language = dict(arg.split("=") for arg in sys.argv[1:] if "=" in arg)
rust_analyzer = "--rust-analyzer" in sys.argv
sourcekit = "--sourcekit" in sys.argv
sourcekit_legacy = "--sourcekit-legacy" in sys.argv
phase = 0

def send_message(**message):
    data = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sink.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    sink.flush()

def send(request, result):
    send_message(id=request["id"], result=result)

def send_status(quiescent):
    send_message(method="experimental/serverStatus", params={"health": "ok", "quiescent": quiescent})

while True:
    header = source.readline()
    if not header:
        break
    size = int(header.split(b":", 1)[1])
    assert source.readline() == b"\r\n"
    request = json.loads(source.read(size))
    if rust_analyzer and "method" not in request:
        assert request["id"] == "workspace-settings"
        assert request["result"] == [None]
        phase = 3
        send_status(True)
        continue
    method = request["method"]
    params = request["params"]

    if method == "initialize":
        assert phase == 0
        phase = 1
        assert params["rootUri"].startswith("file://")
        result = {"capabilities": {"callHierarchyProvider": True}}
        if rust_analyzer:
            assert params["capabilities"]["experimental"]["serverStatusNotification"] is True
            assert params["initializationOptions"]["files"]["exclude"] == [".toolchain", "tools/local cache"]
            result["serverInfo"] = {"name": "rust-analyzer"}
        if sourcekit:
            result["capabilities"]["experimental"] = {"sourcekit/workspace/synchronize": {"version": 1}}
        send(request, result)
    elif method == "initialized":
        assert phase == 1
        phase = 2
    elif method == "textDocument/didOpen":
        assert phase in {2, 3}
        document = params["textDocument"]
        if expected_language:
            extension = document["uri"].rsplit(".", 1)[-1]
            assert document["languageId"] == expected_language[extension]
        opened[document["uri"]] = document["text"].splitlines()
        if rust_analyzer and len(opened) == 1:
            send_status(False)
            send_message(id="workspace-settings", method="workspace/configuration", params={"items": [{}]})
    elif method in {"sourcekit/workspace/synchronize", "workspace/synchronize"}:
        if sourcekit or sourcekit_legacy:
            assert method == ("sourcekit/workspace/synchronize" if sourcekit else "workspace/synchronize")
            assert phase == 2 and opened and params == {"index": True}
            phase = 3
            send(request, {})
        else:
            send_message(id=request["id"], error={"code": -32601, "message": "method not found"})
    elif method == "textDocument/prepareCallHierarchy":
        assert phase == (3 if rust_analyzer or sourcekit or sourcekit_legacy else 2)
        if "--empty" in sys.argv:
            send(request, [])
            continue
        uri = params["textDocument"]["uri"]
        pos = params["position"]
        text = opened[uri][pos["line"]]
        name = text[pos["character"]:].split("(")[0]
        assert name in {"foo", "baz"}
        selection = {"start": pos, "end": {**pos, "character": pos["character"] + len(name)}}
        send(request, [{"name": name, "uri": uri, "kind": 12, "range": selection, "selectionRange": selection}])
    elif method == "callHierarchy/outgoingCalls":
        item = params["item"]
        if item["name"] != "foo":
            send(request, [])
            continue
        uri, line, col = next(
            (uri, index, match.start())
            for uri, lines in opened.items()
            for index, line in enumerate(lines)
            if (match := re.search(r"\bbaz\(", line)) and "foo(" not in line
        )
        point = {"line": line, "character": col}
        selection = {"start": point, "end": {**point, "character": col + 3}}
        target = {"name": "baz", "uri": uri, "kind": 12, "range": selection, "selectionRange": selection}
        send(request, [{"to": target, "fromRanges": []}])
    else:
        raise AssertionError(method)
