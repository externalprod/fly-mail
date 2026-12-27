/** Node.js client for the loopback-only FlyMail API. */
export class FlyMail {
  #token;
  #url;

  constructor({token = process.env.FLY_MAIL_TOKEN, port = process.env.FLY_MAIL_PORT || 8787} = {}) {
    if (!/^[a-f0-9]{64}$/i.test(token || '')) throw new Error('Set FLY_MAIL_TOKEN to a 64-digit hex API token.');
    if (!Number.isInteger(Number(port)) || Number(port) < 1 || Number(port) > 65535) {
      throw new RangeError('Invalid FlyMail port');
    }
    this.#url = 'http://127.0.0.1:' + Number(port) + '/api/v1';
    this.#token = token;
  }

  async #call(op, fields = {}) {
    const response = await fetch(this.#url, {
      method: 'POST',
      headers: {authorization: 'Bearer ' + this.#token, 'content-type': 'application/json'},
      body: JSON.stringify({...fields, op}),
      redirect: 'error',
      signal: AbortSignal.timeout(60000)
    });
    const data = await response.json();
    if (!response.ok) {
      throw Object.assign(new Error(data.error || 'FlyMail request failed'), {status: response.status, code: data.code, retryable: data.retryable === true});
    }
    return data;
  }

  status() { return this.#call('status'); }
  list({folder = 'inbox', q = '', page = 0} = {}) { return this.#call('list', {folder, q, page}); }
  read(id) { return this.#call('read', {id}); }
  async download(id) {
    const {eml} = await this.#call('download', {id});
    return Buffer.from(eml, 'base64');
  }
  flag(id, flag, on) { return this.#call('flag', {id, flag, on}); }
  send({to, subject = '', body, reply_to_id}) { return this.#call('send', {to, subject, body, reply_to_id}); }
}
