import { useLayoutEffect, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

export function IconButton({
  label,
  onClick,
  children,
  type,
}: {
  label: string;
  onClick: () => void;
  /** Inside a form it would send that otherwise. */
  type?: "button";
  children: ReactNode;
}) {
  return (
    <button
      type={type}
      className="icon"
      title={label}
      aria-label={label}
      onClick={onClick}
    >
      {children}
    </button>
  );
}
export function Modal({
  title,
  close,
  className,
  children,
}: {
  title: string;
  close: () => void;
  className?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    // Closed, not just taken away, so the keyboard is back where it was.
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      aria-label={title}
      className={className}
      ref={ref}
      onCancel={close}
      onClick={(e) => {
        if (e.target === ref.current) close();
      }}
    >
      <div className="sheet">
        <div className="line">
          <h2>{title}</h2>
          <IconButton label="Close" onClick={close}>
            <X />
          </IconButton>
        </div>
        {children}
      </div>
    </dialog>
  );
}
