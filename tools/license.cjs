#!/usr/bin/env node
/*
 * Herramienta de licencias de Troko Desk.
 *   node tools/license.js gen
 *   node tools/license.js sign --name "Nombre" [--expires 2027-12-31]
 *
 * `gen` crea un par de claves Ed25519 y guarda la privada en
 * TROKO_LICENSE_KEY o en ~/.troko-license-key (NUNCA dentro del proyecto).
 * Copia la clave pública que imprime en LICENSE_PUBLIC_KEY de
 * src-tauri/src/license.rs y vuelve a compilar la app.
 */
const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');

const keyPath = process.env.TROKO_LICENSE_KEY || path.join(os.homedir(), '.troko-license-key');
const cmd = process.argv[2];

function b64url(buf) {
  return Buffer.from(buf).toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
function arg(name, def) {
  const i = process.argv.indexOf('--' + name);
  return i >= 0 ? process.argv[i + 1] : def;
}

if (cmd === 'gen') {
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
  const spki = publicKey.export({ type: 'spki', format: 'der' });
  const rawPub = spki.subarray(spki.length - 32);
  const pem = privateKey.export({ type: 'pkcs8', format: 'pem' });
  fs.mkdirSync(path.dirname(keyPath), { recursive: true });
  fs.writeFileSync(keyPath, pem, { mode: 0o600 });
  console.log('Clave privada guardada en:', keyPath);
  console.log('Clave pública (cópiala en LICENSE_PUBLIC_KEY):');
  console.log(rawPub.toString('base64'));
} else if (cmd === 'sign') {
  const titular = arg('name', 'Usuario');
  const expira = arg('expires', '');
  const pem = fs.readFileSync(keyPath);
  const payload = Buffer.from(
    JSON.stringify({ producto: 'troko-desk', titular, emitida: new Date().toISOString().slice(0, 10), expira })
  );
  const sig = crypto.sign(null, payload, pem);
  console.log(b64url(payload) + '.' + b64url(sig));
} else {
  console.log('Uso: node tools/license.js gen | sign --name "Nombre" [--expires 2027-12-31]');
}
