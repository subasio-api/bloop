/**
 * The LAN Boost page a phone opens from the computer's QR code (`web/boost.html`, served by the
 * desktop app over plain HTTP on its Nearby network). No framework: it has to load fast on a phone
 * and run without `crypto.subtle`.
 */
import './boost.css';
import { loadFileLayer } from '../transfer/fileLayer.ts';
import { BoostApi } from './api.ts';
import { downloadFile, PARALLEL, readOffer, type Offer, type OfferedFile } from './download.ts';
import { boostToken, parseSecret } from './keys.ts';
import { openStore } from './store.ts';
import { upload } from './upload.ts';

const OFFER_POLL_MS = 3000;
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = $('status');

const say = (text: string, bad = false) => {
  status.textContent = text;
  status.classList.toggle('bad', bad);
};

const size = (n: number) =>
  n < 1e6
    ? `${Math.max(1, Math.round(n / 1e3))} KB`
    : n < 1e9
      ? `${(n / 1e6).toFixed(1)} MB`
      : `${(n / 1e9).toFixed(2)} GB`;

/** "12.3 MB/s" since `start`. */
const speed = (bytes: number, start: number) =>
  `${(bytes / 1e6 / Math.max(0.001, (performance.now() - start) / 1000)).toFixed(1)} MB/s`;

function row(list: HTMLElement, text: string): HTMLLIElement {
  const li = document.createElement('li');
  li.textContent = text;
  list.append(li);
  return li;
}

async function main() {
  const secret = parseSecret(location.hash);
  if (!secret)
    return say(
      'This page needs the link from the bloop app’s Boost screen. Scan its code again.',
      true,
    );
  const api = new BoostApi(boostToken(secret));
  try {
    await api.hello();
  } catch (e) {
    return say(String(e instanceof Error ? e.message : e), true);
  }
  const [layer, store] = await Promise.all([loadFileLayer(), openStore()]);
  await store.clear();
  say('Connected to the computer.');
  $('send').hidden = false;
  $('get').hidden = false;

  const input = $<HTMLInputElement>('files');
  input.addEventListener('change', () => {
    const files = [...(input.files ?? [])];
    input.value = '';
    if (!files.length) return;
    const total = files.reduce((n, f) => n + f.size, 0);
    const li = row(
      $('sent'),
      `Sending ${files.length === 1 ? files[0]!.name : `${files.length} files`}…`,
    );
    const start = performance.now();
    let done = 0;
    input.disabled = true;
    void upload(api, layer, secret, files, (n) => {
      done += n;
      li.textContent = `Sending ${size(done)} of ${size(total)} · ${speed(done, start)}`;
    })
      .then(
        () =>
          (li.textContent = `Sent ${files.length === 1 ? files[0]!.name : `${files.length} files`} (${size(total)}) · ${speed(total, start)}`),
      )
      .catch((e: unknown) => {
        li.textContent = `Not sent: ${e instanceof Error ? e.message : String(e)}`;
        li.classList.add('bad');
      })
      .finally(() => (input.disabled = false));
  });

  let shown = '';
  const poll = async () => {
    try {
      const offer = await readOffer(api, layer, secret);
      if (offer && offer.id !== shown) {
        shown = offer.id;
        showOffer(offer);
      }
    } catch (e) {
      say(String(e instanceof Error ? e.message : e), true);
    }
    setTimeout(() => void poll(), OFFER_POLL_MS);
  };

  function showOffer(offer: Offer) {
    const list = $('offer');
    list.replaceChildren();
    const total = offer.files.reduce((n, f) => n + f.size, 0);
    const li = row(
      list,
      `${offer.files.length} ${offer.files.length === 1 ? 'file' : 'files'}, ${size(total)} `,
    );
    const get = document.createElement('button');
    get.textContent = 'Download';
    li.append(get);
    get.onclick = () => {
      get.remove();
      void fetchAll(offer, list);
    };
  }

  async function fetchAll(offer: Offer, list: HTMLElement) {
    const queue = [...offer.files];
    const one = async (file: OfferedFile) => {
      const name = file.path.at(-1) ?? 'file';
      const li = row(list, `${name}: waiting…`);
      const start = performance.now();
      let got = 0;
      try {
        const blob = await downloadFile(api, layer, offer, file, store, (n) => {
          got += n;
          li.textContent = `${name}: ${size(got)} of ${size(file.size)} · ${speed(got, start)}`;
        });
        li.textContent = `${name} (${size(file.size)}) · ${speed(file.size, start)} `;
        const save = document.createElement('a');
        save.href = URL.createObjectURL(blob);
        save.download = name;
        save.textContent = 'Save';
        save.className = 'save';
        li.append(save);
      } catch (e) {
        li.textContent = `${name}: ${e instanceof Error ? e.message : String(e)}`;
        li.classList.add('bad');
      }
    };
    const worker = async () => {
      for (let f = queue.shift(); f; f = queue.shift()) await one(f);
    };
    await Promise.all(Array.from({ length: Math.min(PARALLEL, queue.length) }, worker));
  }

  void poll();
}

void main();
