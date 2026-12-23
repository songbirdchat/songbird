"""Offline regression checks for the key used by optimized development clients."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class DevelopmentKey(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        (self.root / 'dev-ca.crt').write_bytes(b'test')
        self.url = 'https://192.168.1.10:8443'
        self.endpoint = dict(api=self.url, api_name='api.localhost', dev_ca=b'test'.hex())
        self.public = 'a0' * 32
        self.key = dict(id=1, public=self.public)
        self.body = json.dumps(dict(current=1, keys=[self.key]))
        stub = self.root / 'curl'
        stub.write_text("""#!/bin/sh
printf '%s\\n' "$@" > "$ARGS"
printf '%s\\n%s' "$BODY" "$STATUS"
exit "$RESULT"
""")
        stub.chmod(0o700)
        self.args = self.root / 'args'

    def fetch(self, body=None, status='200', result='0'):
        (self.root / 'endpoint.json').write_text(json.dumps(self.endpoint))
        return subprocess.run(
            [Path(__file__).resolve().with_name('dev-backup-key.sh'), self.root],
            text=True, capture_output=True,
            env=dict(os.environ, PATH=str(self.root) + os.pathsep + os.environ['PATH'],
                     ARGS=str(self.args), BODY=self.body if body is None else body,
                     STATUS=status, RESULT=result),
        )

    def test_scoped_request(self):
        run = self.fetch()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(run.stdout, self.public + '\n')
        args = self.args.read_text().splitlines()
        self.assertEqual(args[0], '-q')
        self.assertEqual(args[-1], self.url + '/v1/tokens/keys')
        self.assertEqual(args[args.index('--cacert') + 1], str(self.root / 'dev-ca.crt'))
        self.assertEqual(args[args.index('--noproxy') + 1], '*')
        self.assertFalse({'-L', '--location', '-k', '--insecure'}.intersection(args))

    def test_refuse_before_request(self):
        for url in ('https://8.8.8.8:443', 'http://127.0.0.1:8443',
                    self.url + '/other', self.url.replace('192', 'user@192')):
            self.endpoint['api'] = url
            self.assertNotEqual(self.fetch().returncode, 0)
        self.endpoint.update(api=self.url, dev_ca='00')
        self.assertNotEqual(self.fetch().returncode, 0)
        self.assertFalse(self.args.exists())

    def test_reject_ambiguous_or_incomplete_response(self):
        for opts in (dict(status='302'), dict(result='18'), dict(body=''),
                     dict(body='{"current":2,' + self.body[1:]),
                     dict(body=json.dumps(dict(current=True, keys=[self.key]))),
                     dict(body=json.dumps(dict(current=1, keys=[self.key, self.key]))),
                     dict(body=json.dumps(dict(current=1, keys=[dict(id=1, public='bad')])))):
            with self.subTest(opts=opts):
                run = self.fetch(**opts)
                self.assertNotEqual(run.returncode, 0)
                self.assertEqual(run.stdout, '')


if __name__ == '__main__':
    unittest.main()
