interface LawIdeLogoProps {
  className?: string;
}

export function LawIdeLogo({ className = 'w-6 h-6' }: LawIdeLogoProps) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 100 100"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect width="100" height="100" rx="20" fill="#0A0D12" />
      <g
        stroke="#F4F7FA"
        strokeWidth="7.4"
        strokeLinecap="butt"
        strokeLinejoin="miter"
        strokeMiterlimit="4"
      >
        <path d="M 61 33 L 52 24 L 48 24 L 41 31 L 41 32 L 60 51 L 60 52 L 56 56" />
        <path d="M 39 67 L 48 76 L 52 76 L 59 69 L 59 68 L 40 49 L 40 48 L 44 44" />
      </g>
    </svg>
  );
}
