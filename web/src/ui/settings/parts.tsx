/** The building blocks of the Settings screen. */
export function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2 border-b border-line py-4">
      <h2 className="font-display text-base font-bold">{title}</h2>
      {children}
    </section>
  );
}

export function Toggle({
  label,
  about,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  about: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label className="flex min-h-11 items-center gap-3 text-[13px] font-medium">
      <input
        type="checkbox"
        className="size-5 shrink-0 accent-violet"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span>
        {label}
        <span className="block font-normal text-muted">{about}</span>
      </span>
    </label>
  );
}
