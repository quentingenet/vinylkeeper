import { ToggleButton, ToggleButtonGroup } from "@mui/material";

interface AdminViewToggleProps<View extends string> {
  label: string;
  value: View;
  views: { value: View; label: string }[];
  onChange: (view: View) => void;
}

/** Chooses which list of an admin tab shows, so that only one is on the page at a time. */
export default function AdminViewToggle<View extends string>({ label, value, views, onChange }: AdminViewToggleProps<View>) {
  return (
    <ToggleButtonGroup
      exclusive
      size="small"
      value={value}
      onChange={(_event, next: View | null) => {
        if (next) onChange(next);
      }}
      aria-label={label}
      sx={{ mb: 2 }}
    >
      {views.map((view) => (
        <ToggleButton key={view.value} value={view.value}>
          {view.label}
        </ToggleButton>
      ))}
    </ToggleButtonGroup>
  );
}
