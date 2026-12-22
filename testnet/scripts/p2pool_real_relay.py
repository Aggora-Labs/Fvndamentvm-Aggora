#!/usr/bin/env python3
"""Story 19.16 (D-834): a loopback HTTP relay for testnet/scripts/p2pool_real.sh. Two modes, both on 127.0.0.1 alone:

  --mode tap      a transparent relay between P2Pool and agc_node's merge-mining JSON-RPC port. It changes nothing; it writes one JSON line per
                  request (the method, the body size, the length of `address` for merge_mining_get_aux_block, the node's answer: the error object
                  verbatim, or `aux_diff`/`aux_height`/`status`). P2Pool v4.18.1 logs a JSON-RPC error object as "an unknown error occurred"
                  (docs/operations/merge-mining-beside-tari.md section 7) and the node logs a refused label at no level, so this is the request log of the run.

  --mode netflag  a relay between P2Pool and monerod's RPC that rewrites ONE thing: the network flags (`mainnet`, `testnet`, `stagenet`, `nettype`)
                  of the `get_info` answer, to the network named by --as. Everything else passes byte for byte. ⚠️ This is NOT the configuration
                  Story 19.16's epic names: P2Pool v4.18.1 refuses a regtest monerod ("monerod is on invalid", src/p2pool.cpp:1624-1635 at the pin),
                  and this relay is the rung that tells the unmodified P2Pool what network to assume. P2Pool and monerod are not changed; the record
                  says, wherever a result rests on it, that it does (testnet/results/story-19-16/README.md).

Every line of the log is JSON: {"t": unix seconds, "path", "method", "req_bytes", "status" (HTTP), "resp_bytes", ...}.
"""
import argparse
import http.client
import http.server
import json
import sys
import threading
import time

LOCK = threading.Lock()


def summarise(method, req, resp):
    """What the tap keeps of one exchange: never the whole blob, always the error verbatim."""
    out = {}
    params = req.get("params") if isinstance(req, dict) else None
    if method == "merge_mining_get_aux_block" and isinstance(params, dict):
        out["address_len"] = len(str(params.get("address", "")))
        out["address_head"] = str(params.get("address", ""))[:16]
        out["req_height"] = params.get("height")
    if not isinstance(resp, dict):
        return out
    if "error" in resp:
        out["error"] = resp["error"]
    res = resp.get("result")
    if isinstance(res, dict):
        for k in ("aux_diff", "aux_height", "status", "chain_id", "aux_hash"):
            if k in res:
                out[k] = res[k]
    return out


def make_handler(upstream_host, upstream_port, mode, as_net, log):
    class Relay(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_a):  # the JSON log is the record; no stderr line per request
            pass

        def _read_body(self):
            """The request body: `Content-Length` bytes, or a chunked body read to its zero chunk (DW-2325, Vikram V19.16-4: a chunked request was
            recorded and forwarded as an empty body)."""
            if "chunked" in (self.headers.get("Transfer-Encoding") or "").lower():
                out = b""
                while True:
                    size = int((self.rfile.readline() or b"0").split(b";")[0].strip() or b"0", 16)
                    if size == 0:
                        while self.rfile.readline() not in (b"\r\n", b"\n", b""):     # the trailers, up to the blank line
                            pass
                        return out
                    out += self.rfile.read(size)
                    self.rfile.readline()                                            # the CRLF after the chunk
            n = int(self.headers.get("Content-Length") or 0)
            return self.rfile.read(n) if n else b""

        def _relay(self, verb):
            body = self._read_body()
            headers = {k: v for k, v in self.headers.items() if k.lower() in ("content-type", "accept", "authorization")}
            try:
                c = http.client.HTTPConnection(upstream_host, upstream_port, timeout=150)
                c.request(verb, self.path, body=body if verb == "POST" else None, headers=headers)
                r = c.getresponse()
                data, status, ctype = r.read(), r.status, r.getheader("Content-Type", "application/json")
                c.close()
            except (OSError, http.client.HTTPException) as e:
                data, status, ctype = json.dumps({"relay_error": str(e)}).encode(), 502, "application/json"
            try:
                req = json.loads(body) if body else {}
            except ValueError:
                req = {}
            method = req.get("method") if isinstance(req, dict) else None
            rec = {"t": round(time.time(), 3), "path": self.path, "method": method, "req_bytes": len(body), "status": status}
            if status == 502:
                rec["relay_error"] = json.loads(data).get("relay_error", "the upstream answered 502")     # DW-2325: a transport failure is a record, not a silence
            if mode == "netflag" and method == "get_info" and status == 200:
                try:
                    resp = json.loads(data)
                    res = resp.get("result")
                    if not isinstance(res, dict):
                        raise ValueError("get_info answered no result object")
                    rec["was"] = {k: res.get(k) for k in ("mainnet", "testnet", "stagenet", "nettype")}
                    for k in ("mainnet", "testnet", "stagenet"):
                        res[k] = k == as_net
                    res["nettype"] = as_net
                    data = json.dumps(resp).encode()
                    rec["rewrote_to"] = as_net
                except (ValueError, AttributeError):
                    rec["rewrite_failed"] = True
            if mode == "tap":
                try:
                    resp = json.loads(data)
                except ValueError:
                    resp = None
                rec.update(summarise(method, req, resp))
            rec["resp_bytes"] = len(data)
            with LOCK:
                log.write(json.dumps(rec, sort_keys=True) + "\n")
                log.flush()
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_POST(self):
            self._relay("POST")

        def do_GET(self):
            self._relay("GET")

    return Relay


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mode", choices=("tap", "netflag"), required=True)
    ap.add_argument("--listen-port", type=int, required=True)
    ap.add_argument("--upstream-port", type=int, required=True)
    ap.add_argument("--as", dest="as_net", choices=("mainnet", "testnet", "stagenet"), default=None)
    ap.add_argument("--log", required=True)
    a = ap.parse_args(argv)
    if a.mode == "netflag" and not a.as_net:
        ap.error("--mode netflag needs --as mainnet|testnet|stagenet")
    with open(a.log, "a", encoding="utf-8") as log:
        srv = http.server.ThreadingHTTPServer(("127.0.0.1", a.listen_port), make_handler("127.0.0.1", a.upstream_port, a.mode, a.as_net, log))
        srv.daemon_threads = True
        print(f"relay {a.mode}{' as ' + a.as_net if a.as_net else ''}: 127.0.0.1:{a.listen_port} -> 127.0.0.1:{a.upstream_port}, log {a.log}", flush=True)
        try:
            srv.serve_forever()
        except KeyboardInterrupt:
            pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
