/**
 * The batch-selection tick of a row, a card or a group heading.
 *
 * A real checkbox, so its label, Space and form semantics are the platform's, drawn by GitDash
 * rather than natively: the native box paints in the system accent (the brightest thing in a
 * list where most rows are selected) and loses its box altogether in an inactive window. The
 * wrapping label is the 24px pointer target; the visible box stays at the 14px its column has.
 */
export function BatchCheckbox({
  className,
  inputClassName,
  checked,
  indeterminate = false,
  disabled = false,
  label,
  onChange,
}: {
  /** The wrapper's layout class; the drawing comes from `batch-check`. */
  className: string;
  inputClassName?: string;
  checked: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label
      className={`batch-check ${className}${disabled ? " batch-check-disabled" : ""}`}
      title={disabled ? label : undefined}
    >
      <input
        ref={(input) => {
          if (input) input.indeterminate = indeterminate;
        }}
        type="checkbox"
        className={inputClassName}
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.currentTarget.checked)}
        aria-label={label}
      />
      <span className="batch-check-mark" aria-hidden="true" />
    </label>
  );
}
