import { useId } from "react";
import { FormControl, InputLabel, MenuItem, Select } from "@mui/material";
import { useTranslation } from "react-i18next";
import { listSelectSx } from "@components/Collections/listSelectStyles";
import { fullRowsPageSize } from "@utils/pageSize";

interface PageSizeSelectProps {
  sizes: readonly number[];
  /** One of `sizes`: what the user chose, whatever the cards per row */
  value: number;
  /** Cards per row: each size is shown as it is applied, in full rows */
  columns: number;
  onChange: (size: number) => void;
}

export default function PageSizeSelect({ sizes, value, columns, onChange }: PageSizeSelectProps) {
  const { t } = useTranslation("collections");
  const id = useId();

  return (
    <FormControl sx={{ width: 120, flexShrink: 0 }}>
      <InputLabel id={`${id}-label`} sx={{ color: "text.secondary" }}>
        {t("perPage")}
      </InputLabel>
      <Select
        id={id}
        labelId={`${id}-label`}
        label={t("perPage")}
        value={value}
        onChange={(event) => onChange(Number(event.target.value))}
        sx={listSelectSx}
      >
        {sizes.map((size) => (
          <MenuItem key={size} value={size}>
            {fullRowsPageSize(size, columns)}
          </MenuItem>
        ))}
      </Select>
    </FormControl>
  );
}
