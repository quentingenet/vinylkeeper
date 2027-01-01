import { Box, type Theme } from "@mui/material";
import type { SystemStyleObject } from "@mui/system";
import useDetectMobile from "@hooks/useDetectMobile";
import { COLLECTION_GRID_COLUMN_GAP } from "@components/Collections/collectionGridLayout";
import { CompactCardsContext } from "@components/Collections/compactCards";

interface CollectionGridProps {
  /** Cards per row, from useGridLayout */
  columns: number;
  children: React.ReactNode;
  sx?: SystemStyleObject<Theme>;
}

/** The cards of the lists of collections, as wide as their column. On a phone with two per row, they are compact. */
export default function CollectionGrid({ columns, children, sx }: CollectionGridProps) {
  const { isMobile } = useDetectMobile();
  const gap = isMobile ? 12 : COLLECTION_GRID_COLUMN_GAP;

  return (
    <CompactCardsContext.Provider value={isMobile && columns > 1}>
      <Box
        sx={{
          display: "flex",
          flexWrap: "wrap",
          // One or two collections, or a last row that is not full, sit in the middle of the page
          justifyContent: "center",
          columnGap: `${gap}px`,
          rowGap: isMobile ? `${gap}px` : 3,
          // Each card keeps the width of its column; the tenth of a pixel is for the rounding
          "& > *": { flex: `0 0 calc((100% - ${(columns - 1) * gap}px) / ${columns} - 0.1px)`, minWidth: 0 },
          marginY: isMobile ? 1 : 3,
          ...sx,
        }}
      >
        {children}
      </Box>
    </CompactCardsContext.Provider>
  );
}
