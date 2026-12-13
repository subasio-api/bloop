import { fitWithin, type Preset } from './plan.ts';

const TYPES = ['video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm', 'video/mp4'];

/** The first video type this browser can record, or undefined: then the video tool is hidden. */
export function recordableType(): string | undefined {
  if (typeof MediaRecorder === 'undefined' || typeof HTMLCanvasElement === 'undefined') return undefined;
  if (typeof HTMLCanvasElement.prototype.captureStream !== 'function') return undefined;
  return TYPES.find((t) => MediaRecorder.isTypeSupported(t));
}

/** Why the video tool is not shown, or undefined when it is. */
export function videoUnavailableReason(): string | undefined {
  if (typeof MediaRecorder === 'undefined') return 'MediaRecorder is missing in this browser';
  if (typeof HTMLCanvasElement.prototype.captureStream !== 'function') return 'canvas.captureStream is missing';
  return recordableType() ? undefined : 'no video type can be recorded';
}

/**
 * A smaller video: the browser plays the file into a canvas of the smaller size and records that. It runs in
 * real time (a one-minute video takes about a minute). `onProgress` gets 0 to 1. Returns undefined if the
 * browser cannot play the file, the recording fails or it is cancelled.
 */
export async function shrinkVideo(
  file: Blob,
  preset: Preset,
  onProgress: (fraction: number) => void,
  signal?: AbortSignal,
): Promise<{ blob: Blob; ext: string } | undefined> {
  const type = recordableType();
  if (!type) return undefined;
  const url = URL.createObjectURL(file);
  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  video.src = url;
  try {
    await new Promise<void>((ok, bad) => {
      video.onloadedmetadata = () => ok();
      video.onerror = () => bad(new Error('cannot play'));
    });
    const { width, height } = fitWithin(video.videoWidth, video.videoHeight, preset.maxSide);
    const canvas = document.createElement('canvas');
    // Even sizes: most video encoders need them.
    canvas.width = width + (width % 2);
    canvas.height = height + (height % 2);
    const ctx = canvas.getContext('2d');
    if (!ctx) return undefined;
    const stream = canvas.captureStream(30);
    const source = video as HTMLVideoElement & { captureStream?: () => MediaStream };
    source.captureStream?.().getAudioTracks().forEach((t) => stream.addTrack(t));
    const rec = new MediaRecorder(stream, { mimeType: type, videoBitsPerSecond: preset.videoBps });
    const parts: Blob[] = [];
    rec.ondataavailable = (e) => {
      if (e.data.size) parts.push(e.data);
    };
    const finished = new Promise<boolean>((done) => {
      rec.onstop = () => done(true);
      rec.onerror = () => done(false);
    });
    let stopped = false;
    const end = () => {
      stopped = true;
      if (rec.state !== 'inactive') rec.stop();
    };
    const draw = () => {
      if (stopped) return;
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      if (video.duration > 0) onProgress(Math.min(1, video.currentTime / video.duration));
      if (video.requestVideoFrameCallback) video.requestVideoFrameCallback(draw);
      else requestAnimationFrame(draw);
    };
    video.onended = end;
    signal?.addEventListener('abort', end);
    rec.start(1000);
    await video.play();
    draw();
    const ok = await finished;
    if (!ok || signal?.aborted || !parts.length) return undefined;
    return { blob: new Blob(parts, { type: type.split(';')[0] }), ext: type.startsWith('video/mp4') ? '.mp4' : '.webm' };
  } catch {
    return undefined;
  } finally {
    video.removeAttribute('src');
    URL.revokeObjectURL(url);
  }
}
