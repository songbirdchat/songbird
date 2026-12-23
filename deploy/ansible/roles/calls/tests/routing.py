"""Render both sides of LiveKit discovery without contacting a host.

Run with the repo's Ansible requirements installed. Optionally supply the
songbird-calls binary as the first argument to check the rendered TOML.
"""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

import yaml


ANSIBLE = Path(__file__).resolve().parents[3]
ROLE = ANSIBLE / "roles/calls"
VARS = ANSIBLE / "group_vars/all.yml"


def render(root, names, router=None, overrides=None, expect=True, edges=()):
    # Synthetic inventory and credentials. Only controller-side actions run.
    addresses = {"old": "10.42.1.13", "added": "10.42.1.18", "new": "10.42.1.21"}
    hosts = {
        h: {
            "private_ip": addresses[h],
            "public_ip": "192.0.2." + addresses[h].split(".")[-1],
            "fqdn": h + ".test.invalid",
            **(overrides or {}).get(h, {}),
        }
        for h in names
    }
    inv = {
        "all": {
            "vars": {
                "ansible_connection": "local",
                "private_cidr": "10.42.0.0/16",
                "secrets": {
                    "livekit_valkey_password": "fixture",
                    "livekit_api_key": "fixture",
                },
                **({"livekit_valkey_host": router} if router is not None else {}),
            },
            "children": {
                "calls": {"hosts": hosts},
                "edge": {"hosts": {"api": {"private_ip": "10.42.1.11"}, **dict.fromkeys(edges, {})}},
                "bastion": {"hosts": {"jump": {"private_ip": "10.42.1.10"}}},
                "data": {"hosts": {"db": {"private_ip": "10.42.1.14"}}},
            },
        }
    }
    (root / "hosts.yml").write_text(json.dumps(inv))
    tasks = [{"ansible.builtin.import_tasks": str(ROLE / "tasks/routing.yml")}]
    for name, template in [
        ("livekit", ROLE / "templates/livekit.yaml.j2"),
        ("firewall", ANSIBLE / "roles/firewall/templates/nftables.conf.j2"),
        ("service", ROLE / "templates/service.toml.j2"),
    ]:
        tasks.append({
            "ansible.builtin.template": {
                "src": str(template),
                "dest": str(root / ("{{ inventory_hostname }}." + name)),
                "mode": "0600",
            }
        })
    play = [{"hosts": "calls", "gather_facts": False, "vars_files": [str(VARS)], "tasks": tasks}]
    (root / "play.yml").write_text(json.dumps(play))
    result = subprocess.run(
        ["ansible-playbook", "-i", "hosts.yml", "play.yml"],
        cwd=root,
        text=True,
        env={**os.environ, "ANSIBLE_CONFIG": str(ANSIBLE / "ansible.cfg")},
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if not expect:
        msg = "Place all calls nodes" if edges else "livekit_valkey_host must"
        assert result.returncode and msg in result.stdout, result.stdout
        return
    assert result.returncode == 0, result.stdout
    owner = router or names[0]
    for name in names:
        cfg = yaml.safe_load((root / (name + ".livekit")).read_text())
        assert cfg["redis"]["address"] == addresses[owner] + ":6381"
        assert cfg["redis"]["tls"]["server_name"] == "valkey-livekit." + owner + ".test.invalid"
        assert cfg["redis"]["tls"]["enabled"] and not cfg["room"]["auto_create"]
        firewall = (root / (name + ".firewall")).read_text()
        assert firewall.count("tcp dport 6381") == (len(names) if name == owner else 0)
        service = root / (name + ".service")
        section = service.read_text()
        calls = tomllib.loads(section)["calls"]
        assert calls["valkey_hot"]["addr"] == "10.42.1.14:6379"
        assert calls["webhook_listen"] == "127.0.0.1:9106"
        assert calls["livekit"]["api_url"] == "http://127.0.0.1:7880"
        assert calls["livekit"]["livekit_url"] == "wss://calls.songbird.chat" + (":8443" if edges else "")
        if len(sys.argv) > 1:
            service.write_text('[common]\nenvironment = "staging"\nadmin_listen = "127.0.0.1:9105"\n' + section)
            subprocess.run([sys.argv[1], "--check-config", "--config", service], check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        render(root, ["old"])
        render(root, ["old"], edges=["old"])
        render(root, ["added", "old"], "old", edges=["old"], expect=False)
        render(root, ["added", "old"], "old")
        render(root, ["old", "new", "added"], "old")
        render(root, ["added", "old"], expect=False)
        render(root, ["added", "old"], "api", expect=False)
        render(root, ["added", "old"], "old", {"added": {"livekit_valkey_host": "added"}}, expect=False)
        print("LiveKit routing checks passed")
