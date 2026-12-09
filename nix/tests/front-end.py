"""A bare Front end for the NixOS VM test, speaking JSON over the Daemon's socket.

    front-end.py QUERY          prints the Results, one `extension<TAB>id<TAB>title` per line
    front-end.py --run QUERY    also runs the top Result's primary Action
    front-end.py --wait QUERY   waits for Results that aren't empty, as a Live query's
    front-end.py --app QUERY    first enters the app QUERY's first word names, as
                                `kotodama open --app` does; it goes before --run or --wait
    front-end.py --listen       searches with nothing typed, as a menu does on connecting, and
                                prints `ready`, then, for each View pushed, `view<TAB>extension<TAB>id`
                                and its Items, one `title<TAB>subtitle` per line, and `open<TAB>view`
                                for each request to open, as `kotodama open` sends
"""

import json
import os
import socket
import sys


def send(sock, message):
    payload = json.dumps(message).encode()
    sock.sendall(b"%d\n" % len(payload) + payload)


def recv(reader):
    header = reader.readline()
    if not header:
        sys.exit("front-end: the Daemon hung up")
    return json.loads(reader.read(int(header)))


def listen(sock, reader):
    print("ready", flush=True)
    while True:
        message = recv(reader)
        if message == "close":
            send(sock, "closed")
        if not isinstance(message, dict):
            continue
        if "push_view" in message:
            pushed = message["push_view"]
            view = pushed["view"]
            print("view\t%s\t%s" % (pushed["extension"], view["id"]))
            for item in view["content"].get("list", {}).get("items", []):
                print("%s\t%s" % (item["title"], item.get("subtitle") or ""))
            sys.stdout.flush()
        elif "open" in message:
            print("open\t%s" % (message["open"].get("view") or ""), flush=True)


def main():
    args = sys.argv[1:]
    app = args[:1] == ["--app"]
    if app:
        args = args[1:]
    run = args[:1] == ["--run"]
    wait = args[:1] == ["--wait"]
    query = " ".join(args[1:] if run or wait else args)

    sock = socket.socket(socket.AF_UNIX)
    sock.settimeout(10)
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "kotodama.sock"))
    reader = sock.makefile("rb")
    # The handshake: this Front end speaks JSON only.
    send(sock, {"version": 1, "minor": 0, "formats": ["json"]})
    recv(reader)
    if args == ["--listen"]:
        # A menu sends its first query as it connects, as the QML Front end
        # does: until it has searched, the Daemon takes it for a command such
        # as `kotodama check`, and passes it no `kotodama open`. It is ready
        # once the Results show the query arrived.
        send(sock, {"query": {"text": ""}})
        while not (isinstance(message := recv(reader), dict) and "results" in message):
            pass
        # Runs until the test ends it.
        sock.settimeout(None)
        listen(sock, reader)

    if app:
        word = query.split()[0]
        # In the app with nothing typed, the query is the word and a space.
        query = word + " " + query[len(word) :].lstrip()
        send(sock, {"open": {"query": word + " ", "view": None}})
    send(sock, {"query": {"text": query}})
    while True:
        message = recv(reader)
        if isinstance(message, dict) and "results" in message:
            results = message["results"]["results"]
            shown = message["results"]["version"]
            if results or not wait:
                break
    for result in results:
        print("%s\t%s\t%s" % (result["extension"], result["item"]["id"], result["item"]["title"]))
    if not run:
        return

    if not results:
        sys.exit("front-end: nothing to run")
    top = results[0]
    send(
        sock,
        {
            "run_action": {
                "result": {"extension": top["extension"], "id": top["item"]["id"]},
                "shown": shown,
                "action": {"extension": top["extension"], "id": top["item"]["actions"][0]["id"]},
            }
        },
    )
    while True:
        message = recv(reader)
        if message == "close":
            send(sock, "closed")
            return
        if isinstance(message, dict) and "action_failed" in message:
            sys.exit("front-end: " + message["action_failed"]["message"])


main()
