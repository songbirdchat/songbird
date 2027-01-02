"""Render real Ansible templates locally and check them with the six service binaries."""

import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

import yaml

ANSIBLE = Path(__file__).resolve().parents[3]
ROLE = ANSIBLE / "roles/songbird"
BIN = Path(sys.argv[1]).resolve()
VARS = ANSIBLE / "group_vars/all.yml"
settings = yaml.safe_load(VARS.read_text())
roles = settings["songbird_services_by_role"]
files = settings["songbird_secret_files"]


def render(root, count, environment, invalid=None, router="valkey"):
    inventory = {}
    for i, role in enumerate(["data", "edge", "calls", "worker"]):
        size = (2 if invalid == "shared data host" else 1) if role == "data" else count
        hosts = {
            f"{role}-{j}": {
                "private_ip": f"10.42.{i}.{10+j}",
                "fqdn": f"{role}-{j}.stage.songbird.internal",
            }
            for j in reversed(range(size))
        }
        inventory[role] = {"hosts": hosts}

    inventory["bastion"] = {"hosts": {"jump": {"private_ip": "10.42.7.11"}}}
    config = {
        "private_cidr": "10.42.0.0/16",
        "songbird_ingress_ips": ["10.42.7.12"],
        "ansible_connection": "local",
        "ansible_python_interpreter": sys.executable,
        "songbird_env_kind": environment,
        "songbird_env": "stage",
        "songbird_router": router,
        "songbird_kt_publisher": "worker-0",
        "livekit_valkey_host": "calls-0",
        "secrets": {
            **{name: "fixture" for manifest in files.values() for name in manifest},
            "push_public_key": "09" + "00" * 31,
            "moderation_public_key": "09" + "00" * 31,
            "support_public_key": "09" + "00" * 31,
            "livekit_api_key": "example",
            "push_apns_team_id": "ABCDE12345",
            "push_apns_key_id": "ABCDE12345",
            "backup_s3_bucket": "example-journal",
            "abuse_limits": {"reports": 9, "limit_days": 3},
        },
    }
    if count == 1:
        # Beta shape: colocate all six services and data on one host.
        inventory["worker"]["hosts"]["worker-0"].update(
            public_ip="192.0.2.10", private_ip="10.42.0.10"
        )
        for role in ["edge", "calls", "data"]:
            inventory[role] = inventory["worker"]
        del config["livekit_valkey_host"]
        del config["songbird_kt_publisher"]
    if invalid == "songbird_kt_publisher":
        del config["songbird_kt_publisher"]
    if invalid == "same worker on every host":
        inventory["worker"]["hosts"]["worker-1"]["songbird_kt_publisher"] = "worker-1"
    if invalid == "Duplicate private address":
        inventory["edge"]["hosts"]["edge-0"]["private_ip"] = "10.42.1.11"
    if invalid == "placeholder credential":
        config["secrets"]["kt_vrf_key"] = "CHANGE_ME"
    (root / "inventory.yml").write_text(
        json.dumps({"all": {"vars": config, "children": inventory}})
    )
    role_tasks = yaml.safe_load((ROLE / "tasks/main.yml").read_text())
    volumes = next(
        t["community.docker.docker_container"]["volumes"]
        for t in role_tasks
        if "community.docker.docker_container" in t
    )
    tasks = [
        {"ansible.builtin.import_tasks": str(ROLE / "tasks/topology.yml")},
        {
            "ansible.builtin.import_tasks": str(
                ANSIBLE / "roles/calls/tasks/routing.yml"
            ),
            "when": "'calls' in group_names",
        },
        {
            "ansible.builtin.assert": {
                "that": [
                    "mounts | select('search', ':/run/songbird/secrets:ro$') | list == ['/etc/songbird/secrets/' ~ item ~ ':/run/songbird/secrets:ro']",
                ]
            },
            "vars": {"mounts": volumes},
            "loop": [s for names in roles.values() for s in names],
        },
        {
            "ansible.builtin.template": {
                "src": str(ANSIBLE / "roles/firewall/templates/nftables.conf.j2"),
                "dest": str(root / "{{ inventory_hostname }}.nft"),
                "mode": "0600",
            },
            "when": "'edge' in group_names",
        },
    ]
    for role, services in roles.items():
        for service in services:
            template = "push" if service == "push" else "service"
            tasks.append(
                {
                    "ansible.builtin.template": {
                        "src": str(ROLE / f"templates/{template}.toml.j2"),
                        "dest": str(root / f"{{{{ inventory_hostname }}}}.{service}"),
                        "mode": "0600",
                    },
                    "vars": {
                        "item": service,
                        "songbird_calls_template": str(
                            ANSIBLE / "roles/calls/templates/service.toml.j2"
                        ),
                    },
                    "when": f"'{role}' in group_names",
                }
            )
    play = [
        {
            "hosts": "edge:worker:calls",
            "gather_facts": False,
            "vars_files": [str(VARS)],
            "tasks": tasks,
        }
    ]
    (root / "play.yml").write_text(json.dumps(play))
    result = subprocess.run(
        ["ansible-playbook", "-i", "inventory.yml", "play.yml"],
        cwd=root,
        env={**os.environ, "ANSIBLE_CONFIG": str(ANSIBLE / "ansible.cfg")},
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if invalid:
        assert result.returncode and invalid in result.stdout, result.stdout
        return
    assert result.returncode == 0, result.stdout
    configs = {s: [] for services in roles.values() for s in services}
    for role, services in roles.items():
        for host in inventory[role]["hosts"]:
            if role == "edge":
                nft = (root / f"{host}.nft").read_text()
                for source in inventory["edge"]["hosts"].values():
                    assert (
                        f"ip saddr {source['private_ip']} ip daddr {inventory[role]['hosts'][host]['private_ip']} tcp dport 9211"
                        in nft
                    )
                assert ("tcp dport 9213" in nft) == (router == "direct")
                for source in inventory["worker"]["hosts"].values():
                    assert (
                        f"ip saddr {source['private_ip']} ip daddr {inventory[role]['hosts'][host]['private_ip']} tcp dport 9212"
                        in nft
                    )
                assert "ip saddr 10.42.7.12 ip daddr" in nft
            for service in services:
                path = root / f"{host}.{service}"
                cfg = tomllib.loads(path.read_text())
                if service in files:
                    paths = set(
                        re.findall(r"/run/songbird/secrets/(\w+)", path.read_text())
                    )
                    allowed = set(files[service])
                    if service == "worker" and host == "worker-0":
                        allowed.add("kt_vrf_key")
                    assert paths == allowed, (service, paths ^ allowed)
                assert "fixture" not in path.read_text()
                assert service in cfg, f"{host} lacks [{service}]"
                result = subprocess.run(
                    [BIN / f"songbird-{service}", "--config", path, "--check-config"],
                    capture_output=True, text=True,
                )
                if service == "delivery":
                    if router != "direct":
                        assert result.returncode != 0 and "direct Compio routing" in result.stderr, result.stderr
                    elif result.returncode:
                        # Developer binaries may omit libfdb_c. A release must accept this file.
                        assert "build delivery with the foundationdb feature" in result.stderr, result.stderr
                        assert not os.environ.get("SONGBIRD_REQUIRE_FDB"), result.stderr
                else:
                    result.check_returncode()
                configs[service].append(cfg[service])
    expected = {
        (h["private_ip"] + ":9212", "delivery." + h["fqdn"])
        for h in inventory["edge"]["hosts"].values()
    }
    assert len({c["cluster"]["node_name"] for c in configs["delivery"]}) == count
    assert len({c["cluster"]["link_advertise"] for c in configs["delivery"]}) == count
    assert sum("kt_vrf_key" in c for c in configs["worker"]) == 1
    for delivery in configs["delivery"]:
        assert delivery["registry"]["surrealdb"]["user"] == "db:registry_delivery"
    for service, section, database in [
        ("api", "surrealdb", "songbird"),
        ("worker", "surrealdb", "songbird"),
        ("billing", "surrealdb", "billing"),
        ("api", "push_tokens", "push"),
        ("worker", "push_tokens", "push"),
        ("push", "push_tokens", "push"),
    ]:
        for service_cfg in configs[service]:
            assert service_cfg[section]["database"] == database
            assert service_cfg[section]["user"].startswith("db:")
    for worker in configs["worker"]:
        assert {(n["addr"], n["name"]) for n in worker["delivery"]["nodes"]} == expected
    for api in configs["api"]:
        assert (
            api["calls"]["livekit_url"] == configs["calls"][0]["livekit"]["livekit_url"]
        )
        assert api["calls"]["secret"] == configs["calls"][0]["livekit"]["secret"]
        for d in configs["delivery"]:
            assert d["mailbox"]["backend"] == "foundationdb"
            assert any(n["addr"] == d["cluster"]["link_advertise"]
                       and n["name"] == d["cluster"]["node_name"] for n in api["send"]["nodes"])
            assert d["router"]["backend"] == api["send"]["router"] == router
            assert ("direct" in d["router"]) == (router == "direct")
            assert d["router"]["valkey"]["addr"] == api["send"]["valkey"]["addr"]
    for service in ("worker", "push", "api", "delivery"):
        assert all(
            c["jobs"]["valkey"]["addr"] == "10.42.0.10:6380" for c in configs[service]
        )
    if count == 1:
        assert configs["calls"][0]["webhook_listen"] == "127.0.0.1:9106"
        assert configs["api"][0]["calls"]["livekit_url"].endswith(":8443")
        assert "ip daddr 192.0.2.10 tcp dport { 443, 5349, 8443, 7881 }" in nft
    for cfg in configs["billing"]:
        assert cfg["environment"] == (
            "production" if environment == "production" else "sandbox"
        )
        assert cfg["tokens"]["secret"] == configs["api"][0]["tokens"]["secret"]
    print(environment, count * 6, "service configs verified")


if __name__ == "__main__":
    for size, env in [(3, "staging"), (1, "production")]:
        with tempfile.TemporaryDirectory() as work:
            render(Path(work), size, env)
        with tempfile.TemporaryDirectory() as work:
            render(Path(work), size, env, router="direct")
    for reason in [
        "shared data host",
        "Duplicate private address",
        "songbird_kt_publisher",
        "same worker on every host",
        "placeholder credential",
    ]:
        with tempfile.TemporaryDirectory() as work:
            render(Path(work), 2, "staging", reason)
            print("Rejected:", reason)
