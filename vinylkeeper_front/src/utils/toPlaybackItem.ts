import { logger } from "@utils/logger";
import type { LatestAddition } from "@models/IDashboardStats";
import type { PlaybackItem } from "@components/Modals/PlaybackModal";
import type { SpinningNowAlbum } from "@models/ISpinningNow";
import type { DiscogsData } from "@models/IRequestProxy";

export function toPlaybackItem(
  addition: LatestAddition | undefined,
  type: "album" | "artist"
): PlaybackItem | null {
  if (!addition) return null;

  const externalId = addition.external_id
    ? addition.external_id
    : addition.id.toString();

  // Validate that external ID is numeric
  if (!/^\d+$/.test(externalId)) {
    logger.warn(
      `Non-numeric external ID for ${type}:`,
      externalId,
      addition
    );
    return null;
  }

  // Album titles are stored as "Artist - Title" (same convention as
  // MediaCard.tsx and the backend's export_service._split_album_title).
  const artist =
    type === "album" ? addition.name.split(" - ")[0] || "" : addition.name;

  return {
    id: externalId,
    title: addition.name,
    artist,
    image_url: addition.image_url,
    itemType: type,
  };
}

export function spinningNowAlbumToPlaybackItem(album: SpinningNowAlbum): PlaybackItem {
  return {
    id: album.external_album_id,
    title: album.title ?? "",
    artist: album.artist_name ?? album.title?.split(" - ")[0] ?? "",
    image_url: album.image_url ?? undefined,
    itemType: "album",
    // On the user's own shelves the modal lists the pressings they own; a record of the
    // community they do not have shows its Discogs pressing instead
    ...(album.collections.length > 0 ? { owned: { masterId: album.external_master_id ?? null } } : {}),
  };
}

/** A result of the Discogs search (album or artist), for the details modal. */
export function searchResultToPlaybackItem(item: DiscogsData, isArtist: boolean): PlaybackItem {
  const title = item.title || item.name || "";
  return {
    id: item.id,
    title,
    artist: isArtist ? title : item.artist?.name || "",
    image_url: item.picture || "",
    itemType: isArtist ? "artist" : "album",
  };
}
