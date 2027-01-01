import { Box } from "@mui/material";
import {
  type CollectionAlbumResponse,
  type CollectionArtistResponse,
} from "@services/CollectionApiService";
import MediaCard from "@components/Collections/MediaCard";
import PaginationWithEllipsis from "@components/UI/PaginationWithEllipsis";
import CardGrid from "@components/Collections/CardGrid";
import type { GridLayout } from "@components/Collections/collectionGridLayout";

type CollectionItem = CollectionAlbumResponse | CollectionArtistResponse;

interface CollectionItemGridProps {
  items: CollectionItem[];
  layout: GridLayout;
  itemType: "album" | "artist";
  onPlay: (item: CollectionItem) => void;
  onDelete?: (item: CollectionItem) => void;
  // Without it every item can be deleted when onDelete is given
  canDelete?: (item: CollectionItem) => boolean;
  imageSize: { w: number; h: number; q: number };
  totalPages?: number;
  page?: number;
  onPageChange?: (page: number) => void;
  isMobile?: boolean;
}

export default function CollectionItemGrid({
  items,
  layout,
  itemType,
  onPlay,
  onDelete,
  canDelete,
  imageSize,
  totalPages,
  page,
  onPageChange,
  isMobile,
}: CollectionItemGridProps) {
  return (
    <>
      <CardGrid layout={layout}>
        {items.map((item) => (
          <MediaCard
            key={item.id}
            item={item}
            itemType={itemType}
            onPlay={() => onPlay(item)}
            onDelete={onDelete && (canDelete?.(item) ?? true) ? () => onDelete(item) : undefined}
            imageSize={imageSize}
          />
        ))}
      </CardGrid>
      {totalPages && totalPages > 1 && page && onPageChange && (
        <Box sx={{ display: "flex", justifyContent: "center", mt: 3 }}>
          <PaginationWithEllipsis
            count={totalPages}
            page={page}
            onChange={onPageChange}
            color="primary"
            size={isMobile ? "medium" : "large"}
          />
        </Box>
      )}
    </>
  );
}
