import test from 'node:test';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {FlyMail} from './client.js';

test('reject invalid port or token', () => {
  assert.throws(() => new FlyMail({token: 'x'}));
  assert.throws(() => new FlyMail({token: 'a'.repeat(64), port: 65536}));
});

test('send only to loopback, preserve status errors, decode EML', async t => {
  const token = 'b'.repeat(64);
  const server = createServer(async (req, res) => {
    assert.equal(req.method, 'POST');
    assert.equal(req.url, '/api/v1');
    assert.equal(req.headers.authorization, 'Bearer ' + token);
    let data = '';
    for await (const chunk of req) data += chunk;
    const value = JSON.parse(data);
    if (value.op === 'send') {
      assert.equal(value.reply_to_id, 'parent');
      res.writeHead(403);
      res.end(JSON.stringify({error:'Sending is disabled', code:'forbidden', retryable:false}));
    } else res.end(JSON.stringify({...value, eml:'SGVsbG8='}));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  const client = new FlyMail({token, port:server.address().port});
  assert.equal((await client.status()).op, 'status');
  assert.equal((await client.list({q:'Test'})).q, 'Test');
  assert.equal((await client.read('id')).id, 'id');
  assert.equal((await client.download('id')).toString(), 'Hello');
  assert.equal((await client.flag('id', 'star', false)).on, false);
  await assert.rejects(client.send({to:'test@example.test', body:'Test',reply_to_id:'parent'}), {status:403, code:'forbidden',retryable:false});
});
