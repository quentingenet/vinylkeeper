interface MoodOption {
  name: string;
  description: string | null;
  albums_count: number;
}

interface EraOption {
  /** First year of the decade, e.g. 1970 */
  decade: number;
  albums_count: number;
}

interface GenreOption {
  name: string;
  albums_count: number;
}

interface CollectionOption {
  id: number;
  name: string;
  albums_count: number;
}

export interface SpinningNowOptions {
  /** Records of the scope asked */
  total_albums: number;
  moods: MoodOption[];
  eras: EraOption[];
  genres: GenreOption[];
  /** Always the user's own collections holding records, whatever the scope */
  collections: CollectionOption[];
}

/** The member's own collections, or the public collections and shown wishlists of everyone */
export type SpinningNowScope = "mine" | "community";

export interface SpinningNowSource {
  scope: SpinningNowScope;
  /** Community only: leaves out the works the member already has */
  hideOwned: boolean;
}

/** One page of a shuffle: the same seed keeps the same order from page to page */
export interface SpinningNowShuffle {
  seed: string;
  page: number;
}

export interface SpinningNowFilters {
  moods: string[];
  eras: number[];
  genres: string[];
  collections: number[];
}

interface CollectionRef {
  id: number;
  name: string;
}

export interface SpinningNowAlbum {
  id: number;
  external_album_id: string;
  /** The work: to find every pressing the user owns */
  external_master_id?: string | null;
  title: string | null;
  artist_name: string | null;
  image_url: string | null;
  /** Original release year, or pressing year when unknown */
  year: number | null;
  genres: string[];
  styles: string[];
  moods: string[];
  /** The user's own collections holding this album, empty when they do not have it */
  collections: CollectionRef[];
}

export interface SpinningNowResult {
  total: number;
  items: SpinningNowAlbum[];
}
