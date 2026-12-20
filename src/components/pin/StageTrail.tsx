type StageTrailProps = {
  stages: readonly string[];
  current?: number;
  label?: string;
};

export function StageTrail({ stages, current, label }: StageTrailProps) {
  return (
    <ol
      aria-label={label}
      className="mt-4 grid text-center text-[11px] leading-tight"
      style={{ gridTemplateColumns: `repeat(${stages.length}, minmax(0, 1fr))` }}
    >
      {stages.map((stage, i) => {
        const active = i === current;
        return (
          <li
            key={i}
            aria-current={active ? 'step' : undefined}
            className="relative flex min-w-0 flex-col items-center gap-2 px-0.5"
          >
            {i > 0 && (
              <span aria-hidden className="absolute start-[-50%] top-[7px] h-0.5 w-full bg-raised-2" />
            )}
            <span
              aria-hidden
              className={`relative z-10 size-4 rounded-full border-2 ${active
                ? 'scale-125 border-raised bg-link ring-2 ring-link'
                : 'border-raised-2 bg-raised'}`}
            />
            <span
              className={`max-w-full rounded-md px-1 py-1 wrap-anywhere ${active
                ? 'bg-link font-bold text-raised'
                : i < (current ?? 0) ? 'text-muted' : 'text-muted opacity-70'}`}
            >
              {stage}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
