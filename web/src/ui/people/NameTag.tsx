/** The name under a desk; double-click it (or use the menu) to rename in place. */
export function NameTag({
  name,
  editing,
  onEdit,
  onSave,
  onCancel,
}: {
  name: string;
  editing: boolean;
  onEdit: () => void;
  onSave: (name: string) => void;
  onCancel: () => void;
}) {
  return editing ? (
    <input
      autoFocus
      defaultValue={name}
      aria-label="New name"
      onBlur={(e) => onSave(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') onSave(e.currentTarget.value);
        if (e.key === 'Escape') onCancel();
      }}
      className="w-28 rounded-lg border border-edge bg-card px-2 py-0.5 text-center text-sm font-bold text-text outline-none"
    />
  ) : (
    <span
      onDoubleClick={onEdit}
      title={name}
      className="w-max max-w-[9.5rem] truncate rounded-full bg-card px-2 text-sm font-bold leading-tight text-text"
    >
      {name}
    </span>
  );
}
