declare namespace Cloudflare {
  interface Env {
    Room: DurableObjectNamespace<import('./src/index').Room>;
    ICE_TOKEN_SECRET?: string;
    TURN_KEY_ID?: string;
    TURN_KEY_API_TOKEN?: string;
  }
}
