// What the phone's screens say about the network, wherever they say it.
import { useEffect, useState } from "react";
import { relayNotice } from "./home";

/** True while the browser reports no network at all. Wi-Fi without internet
    still reads as online, so this only names a phone that is truly cut off. */
export function useOnline() {
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const on = () => setOnline(true);
    const off = () => setOnline(false);
    window.addEventListener("online", on);
    window.addEventListener("offline", off);
    return () => {
      window.removeEventListener("online", on);
      window.removeEventListener("offline", off);
    };
  }, []);
  return online;
}

/** A calm notice, shown only while there is no network. Nothing is blocked:
    the person can still look, and transfers pick up when the network is back. */
export function Offline() {
  if (useOnline()) return null;
  return (
    <p className="hint" role="status" data-offline>
      This phone is offline. Join Wi-Fi or turn on mobile data to connect.
    </p>
  );
}

/** A calm line when this phone could not use the owner's relay and waits on
    the public one instead (see `relayNotice`). Hidden while offline, where the
    offline notice says more. Nothing is blocked. */
export function RelayNotice({ home }: { home?: string }) {
  const online = useOnline();
  const text = relayNotice(home);
  if (!online || !text) return null;
  return (
    <p className="hint" role="status" data-relay>
      {text}
    </p>
  );
}
