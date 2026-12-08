-- Baseline: the schema of the last Alembic revision (d5f1b8e3a2c6), dumped from a database
-- migrated by Alembic, and the moods its migrations inserted. The other reference rows are
-- written by the API at startup. A database Alembic already migrated is not run through this
-- file: `vinylkeeper-api migrate` records it as applied (see crates/api/src/migrate.rs).

--
-- Name: pg_trgm; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;

--
-- Name: album_moods; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.album_moods (
    album_id integer NOT NULL,
    mood_id integer NOT NULL,
    source character varying(10) NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_album_moods_source CHECK (((source)::text = ANY ((ARRAY['rule'::character varying, 'llm'::character varying, 'user'::character varying])::text[])))
);

--
-- Name: COLUMN album_moods.source; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.album_moods.source IS 'Who assigned the mood: ''rule'', ''llm'' or ''user''';

--
-- Name: album_price_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.album_price_requests (
    album_id integer NOT NULL,
    requested_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: album_prices; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.album_prices (
    album_id integer NOT NULL,
    status character varying(10) NOT NULL,
    price_very_good numeric(10,2),
    price_very_good_plus numeric(10,2),
    price_near_mint numeric(10,2),
    suggestions jsonb,
    fetched_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_album_prices_status CHECK (((status)::text = ANY ((ARRAY['ok'::character varying, 'none'::character varying])::text[])))
);

--
-- Name: COLUMN album_prices.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.album_prices.status IS '''ok'', or ''none'' when Discogs has no price';

--
-- Name: COLUMN album_prices.suggestions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.album_prices.suggestions IS 'Every condition, keyed like vinyl_states.name';

--
-- Name: albums; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.albums (
    id integer NOT NULL,
    external_album_id character varying(255) NOT NULL,
    title character varying(512),
    external_source_id integer NOT NULL,
    image_url character varying(1024),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    external_master_id character varying(255),
    release_year smallint,
    original_year smallint,
    artist_name character varying(512),
    genres text[],
    styles text[],
    enriched_at timestamp with time zone,
    enrichment_status character varying(20),
    country character varying(100),
    label character varying(512),
    catno character varying(255),
    formats text[],
    CONSTRAINT ck_albums_enrichment_status CHECK (((enrichment_status)::text = ANY ((ARRAY['ok'::character varying, 'pending_master'::character varying, 'not_found'::character varying])::text[])))
);

--
-- Name: COLUMN albums.external_album_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.external_album_id IS 'External Album ID as string';

--
-- Name: COLUMN albums.title; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.title IS 'Cached title of the album';

--
-- Name: COLUMN albums.image_url; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.image_url IS 'Cached album cover';

--
-- Name: COLUMN albums.external_master_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.external_master_id IS 'External master ID (groups pressings of the same work)';

--
-- Name: COLUMN albums.release_year; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.release_year IS 'Year of this pressing';

--
-- Name: COLUMN albums.original_year; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.original_year IS 'Original release year of the work (master)';

--
-- Name: COLUMN albums.artist_name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.artist_name IS 'Artist names of the release';

--
-- Name: COLUMN albums.enriched_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.enriched_at IS 'When the release metadata was fetched; NULL = not enriched yet';

--
-- Name: COLUMN albums.enrichment_status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.enrichment_status IS '''ok'' | ''pending_master'' | ''not_found''';

--
-- Name: COLUMN albums.country; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.country IS 'Country of this pressing';

--
-- Name: COLUMN albums.label; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.label IS 'First label of this pressing';

--
-- Name: COLUMN albums.catno; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.catno IS 'Catalogue number';

--
-- Name: COLUMN albums.formats; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.albums.formats IS 'Format descriptions (LP, Reissue, Mono...); NULL = not fetched yet';

--
-- Name: albums_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.albums_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: albums_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.albums_id_seq OWNED BY public.albums.id;

--
-- Name: artists; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.artists (
    id integer NOT NULL,
    external_artist_id character varying(255) NOT NULL,
    title character varying(512),
    image_url character varying(1024),
    external_source_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: COLUMN artists.external_artist_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.artists.external_artist_id IS 'External Artist ID as string';

--
-- Name: COLUMN artists.title; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.artists.title IS 'Name of the artist';

--
-- Name: COLUMN artists.image_url; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.artists.image_url IS 'Artist image URL';

--
-- Name: COLUMN artists.external_source_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.artists.external_source_id IS 'Reference to external source (e.g. MusicBrainz)';

--
-- Name: artists_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.artists_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: artists_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.artists_id_seq OWNED BY public.artists.id;

--
-- Name: collection_album; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_album (
    collection_id integer NOT NULL,
    album_id integer NOT NULL,
    created_at timestamp with time zone,
    updated_at timestamp with time zone,
    pressing_confirmed boolean DEFAULT false NOT NULL
);

--
-- Name: COLUMN collection_album.pressing_confirmed; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.collection_album.pressing_confirmed IS 'The owner chose or confirmed this exact release';

--
-- Name: collection_album_copies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_album_copies (
    id integer NOT NULL,
    collection_id integer NOT NULL,
    album_id integer NOT NULL,
    state_record integer,
    state_cover integer,
    acquisition_month_year character varying(7),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: COLUMN collection_album_copies.acquisition_month_year; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.collection_album_copies.acquisition_month_year IS 'Format: YYYY-MM';

--
-- Name: collection_album_copies_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collection_album_copies_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: collection_album_copies_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collection_album_copies_id_seq OWNED BY public.collection_album_copies.id;

--
-- Name: collection_artist; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_artist (
    collection_id integer NOT NULL,
    artist_id integer NOT NULL,
    created_at timestamp with time zone,
    updated_at timestamp with time zone
);

--
-- Name: collection_reports; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_reports (
    id integer NOT NULL,
    collection_id integer NOT NULL,
    user_id integer,
    reason character varying(20) NOT NULL,
    comment character varying(500),
    status character varying(10) DEFAULT 'open'::character varying NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    resolved_at timestamp with time zone,
    resolved_by_id integer,
    CONSTRAINT ck_collection_reports_reason CHECK (((reason)::text = ANY ((ARRAY['offensive'::character varying, 'spam'::character varying, 'other'::character varying])::text[]))),
    CONSTRAINT ck_collection_reports_status CHECK (((status)::text = ANY ((ARRAY['open'::character varying, 'resolved'::character varying, 'dismissed'::character varying])::text[])))
);

--
-- Name: COLUMN collection_reports.reason; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.collection_reports.reason IS 'offensive, spam or other';

--
-- Name: COLUMN collection_reports.comment; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.collection_reports.comment IS 'What is wrong, in the member''s words';

--
-- Name: collection_reports_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collection_reports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: collection_reports_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collection_reports_id_seq OWNED BY public.collection_reports.id;

--
-- Name: collections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collections (
    id integer NOT NULL,
    name character varying(255) NOT NULL,
    description character varying(255),
    is_public boolean NOT NULL,
    mood_id integer,
    owner_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    saved_from_collection_id integer,
    share_token character varying(32) DEFAULT replace((gen_random_uuid())::text, '-'::text, ''::text) NOT NULL,
    CONSTRAINT check_collection_name_length CHECK ((length((name)::text) >= 1))
);

--
-- Name: collections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collections_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: collections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collections_id_seq OWNED BY public.collections.id;

--
-- Name: discogs_api_usage; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.discogs_api_usage (
    hour timestamp with time zone NOT NULL,
    source character varying(20) NOT NULL,
    calls integer NOT NULL,
    rate_limited integer NOT NULL,
    min_remaining integer
);

--
-- Name: COLUMN discogs_api_usage.hour; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_api_usage.hour IS 'Start of the hour, UTC';

--
-- Name: COLUMN discogs_api_usage.source; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_api_usage.source IS 'search, metadata, price, import, enrichment or oauth';

--
-- Name: COLUMN discogs_api_usage.rate_limited; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_api_usage.rate_limited IS 'Answers 429 among the calls';

--
-- Name: COLUMN discogs_api_usage.min_remaining; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_api_usage.min_remaining IS 'Lowest X-Discogs-Ratelimit-Remaining seen in the hour, null when not sent';

--
-- Name: discogs_connections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.discogs_connections (
    user_id integer NOT NULL,
    discogs_user_id bigint NOT NULL,
    discogs_username character varying(100) NOT NULL,
    access_token text NOT NULL,
    access_secret text NOT NULL,
    connected_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: COLUMN discogs_connections.discogs_user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_connections.discogs_user_id IS 'Discogs id of the authorized account';

--
-- Name: COLUMN discogs_connections.discogs_username; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_connections.discogs_username IS 'Username given by /oauth/identity';

--
-- Name: COLUMN discogs_connections.access_token; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_connections.access_token IS 'Encrypted';

--
-- Name: COLUMN discogs_connections.access_secret; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_connections.access_secret IS 'Encrypted';

--
-- Name: discogs_imports; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.discogs_imports (
    id integer NOT NULL,
    user_id integer NOT NULL,
    collection_id integer,
    discogs_username character varying(100) NOT NULL,
    saved_copy_collection_id integer,
    saved_copy_name character varying(255),
    created_collection boolean DEFAULT false NOT NULL,
    status character varying(20) DEFAULT 'queued'::character varying NOT NULL,
    pages_total integer DEFAULT 0 NOT NULL,
    pages_done integer DEFAULT 0 NOT NULL,
    items_total integer DEFAULT 0 NOT NULL,
    vinyl_found integer DEFAULT 0 NOT NULL,
    other_formats integer DEFAULT 0 NOT NULL,
    added integer DEFAULT 0 NOT NULL,
    copies_added integer DEFAULT 0 NOT NULL,
    already_in_collection integer DEFAULT 0 NOT NULL,
    other_pressings integer DEFAULT 0 NOT NULL,
    in_other_collections integer DEFAULT 0 NOT NULL,
    error_message character varying(255),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    finished_at timestamp with time zone,
    include_wantlist boolean DEFAULT false NOT NULL,
    phase character varying(20) DEFAULT 'collection'::character varying NOT NULL,
    wantlist_items_total integer DEFAULT 0 NOT NULL,
    wantlist_vinyl_found integer DEFAULT 0 NOT NULL,
    wantlist_other_formats integer DEFAULT 0 NOT NULL,
    wantlist_added integer DEFAULT 0 NOT NULL,
    wantlist_already_in_wishlist integer DEFAULT 0 NOT NULL,
    wantlist_owned integer DEFAULT 0 NOT NULL,
    wantlist_other_pressings_owned integer DEFAULT 0 NOT NULL,
    wantlist_error character varying(255),
    CONSTRAINT ck_discogs_imports_phase CHECK (((phase)::text = ANY ((ARRAY['collection'::character varying, 'wantlist'::character varying])::text[]))),
    CONSTRAINT ck_discogs_imports_status CHECK (((status)::text = ANY ((ARRAY['queued'::character varying, 'running'::character varying, 'done'::character varying, 'failed'::character varying])::text[])))
);

--
-- Name: COLUMN discogs_imports.created_collection; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.created_collection IS 'The collection was created for this import (removed if it fails empty)';

--
-- Name: COLUMN discogs_imports.items_total; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.items_total IS 'Discogs items, every format';

--
-- Name: COLUMN discogs_imports.vinyl_found; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.vinyl_found IS 'Distinct vinyl releases';

--
-- Name: COLUMN discogs_imports.other_formats; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.other_formats IS 'Items skipped: not vinyl';

--
-- Name: COLUMN discogs_imports.added; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.added IS 'Releases added to the collection';

--
-- Name: COLUMN discogs_imports.copies_added; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.copies_added IS 'Copies, duplicates included';

--
-- Name: COLUMN discogs_imports.other_pressings; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.other_pressings IS 'Added releases whose work was already in the collection, another pressing';

--
-- Name: COLUMN discogs_imports.in_other_collections; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.in_other_collections IS 'Added releases already in another collection of the user';

--
-- Name: COLUMN discogs_imports.phase; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.phase IS '''collection'' then ''wantlist'': what pages_total and pages_done count';

--
-- Name: COLUMN discogs_imports.wantlist_items_total; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.wantlist_items_total IS 'Every format';

--
-- Name: COLUMN discogs_imports.wantlist_added; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.wantlist_added IS 'Added to the wishlist';

--
-- Name: COLUMN discogs_imports.wantlist_owned; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.wantlist_owned IS 'Skipped: this very pressing is in a collection of the user';

--
-- Name: COLUMN discogs_imports.wantlist_other_pressings_owned; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.wantlist_other_pressings_owned IS 'Added: another pressing of the work is in a collection';

--
-- Name: COLUMN discogs_imports.wantlist_error; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_imports.wantlist_error IS 'Why the wantlist was not imported (the collection was)';

--
-- Name: discogs_imports_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.discogs_imports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: discogs_imports_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.discogs_imports_id_seq OWNED BY public.discogs_imports.id;

--
-- Name: discogs_oauth_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.discogs_oauth_requests (
    request_token character varying(255) NOT NULL,
    request_secret text NOT NULL,
    user_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: COLUMN discogs_oauth_requests.request_secret; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.discogs_oauth_requests.request_secret IS 'Encrypted';

--
-- Name: entity_types; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.entity_types (
    id integer NOT NULL,
    name character varying(50) NOT NULL
);

--
-- Name: entity_types_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.entity_types_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: entity_types_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.entity_types_id_seq OWNED BY public.entity_types.id;

--
-- Name: exchange_rates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.exchange_rates (
    currency character varying(3) NOT NULL,
    rate numeric(12,6) NOT NULL,
    rate_date date NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: COLUMN exchange_rates.rate_date; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.exchange_rates.rate_date IS 'Date the rate was published';

--
-- Name: external_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.external_sources (
    id integer NOT NULL,
    name character varying(100) NOT NULL
);

--
-- Name: external_sources_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.external_sources_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: external_sources_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.external_sources_id_seq OWNED BY public.external_sources.id;

--
-- Name: likes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.likes (
    id integer NOT NULL,
    user_id integer NOT NULL,
    collection_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: likes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.likes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: likes_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.likes_id_seq OWNED BY public.likes.id;

--
-- Name: moderation_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.moderation_requests (
    id integer NOT NULL,
    place_id integer NOT NULL,
    user_id integer NOT NULL,
    status_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    submitted_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: moderation_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.moderation_requests_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: moderation_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.moderation_requests_id_seq OWNED BY public.moderation_requests.id;

--
-- Name: moderation_statuses; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.moderation_statuses (
    id integer NOT NULL,
    name character varying(50) NOT NULL
);

--
-- Name: moderation_statuses_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.moderation_statuses_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: moderation_statuses_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.moderation_statuses_id_seq OWNED BY public.moderation_statuses.id;

--
-- Name: moods; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.moods (
    id integer NOT NULL,
    name character varying(100) NOT NULL,
    description character varying(255)
);

--
-- Name: moods_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.moods_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: moods_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.moods_id_seq OWNED BY public.moods.id;

--
-- Name: place_likes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.place_likes (
    id integer NOT NULL,
    user_id integer NOT NULL,
    place_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: place_likes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.place_likes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: place_likes_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.place_likes_id_seq OWNED BY public.place_likes.id;

--
-- Name: place_reports; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.place_reports (
    id integer NOT NULL,
    place_id integer NOT NULL,
    user_id integer,
    issues character varying(20)[] NOT NULL,
    comment character varying(500),
    status character varying(10) DEFAULT 'open'::character varying NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    resolved_at timestamp with time zone,
    resolved_by_id integer,
    CONSTRAINT ck_place_reports_issues CHECK (((cardinality(issues) > 0) AND (issues <@ ARRAY['name'::character varying, 'description'::character varying, 'address'::character varying, 'website'::character varying, 'type'::character varying, 'closed'::character varying]))),
    CONSTRAINT ck_place_reports_status CHECK (((status)::text = ANY ((ARRAY['open'::character varying, 'resolved'::character varying, 'dismissed'::character varying])::text[])))
);

--
-- Name: COLUMN place_reports.issues; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.place_reports.issues IS 'Among name, description, address, website, type, closed';

--
-- Name: COLUMN place_reports.comment; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.place_reports.comment IS 'What it should be, in the member''s words';

--
-- Name: place_reports_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.place_reports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: place_reports_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.place_reports_id_seq OWNED BY public.place_reports.id;

--
-- Name: place_types; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.place_types (
    id integer NOT NULL,
    name character varying(150) NOT NULL
);

--
-- Name: place_types_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.place_types_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: place_types_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.place_types_id_seq OWNED BY public.place_types.id;

--
-- Name: places; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.places (
    id integer NOT NULL,
    name character varying(255) NOT NULL,
    address character varying(255) NOT NULL,
    city character varying(100) NOT NULL,
    country character varying(100) NOT NULL,
    latitude double precision,
    longitude double precision,
    place_type_id integer NOT NULL,
    submitted_by_id integer,
    is_moderated boolean NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    description character varying(600),
    source_url character varying(255),
    is_valid boolean NOT NULL,
    CONSTRAINT check_latitude_range CHECK (((latitude >= ('-90'::integer)::double precision) AND (latitude <= (90)::double precision))),
    CONSTRAINT check_longitude_range CHECK (((longitude >= ('-180'::integer)::double precision) AND (longitude <= (180)::double precision))),
    CONSTRAINT check_place_name_length CHECK ((length((name)::text) >= 1))
);

--
-- Name: places_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.places_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: places_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.places_id_seq OWNED BY public.places.id;

--
-- Name: refresh_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.refresh_sessions (
    id uuid NOT NULL,
    user_id integer NOT NULL,
    current_jti character varying(32) NOT NULL,
    previous_jti character varying(32),
    client character varying(10) DEFAULT 'web'::character varying NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    rotated_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    revoked_at timestamp with time zone
);

--
-- Name: roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.roles (
    id integer NOT NULL,
    name character varying(50) NOT NULL
);

--
-- Name: roles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.roles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: roles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.roles_id_seq OWNED BY public.roles.id;

--
-- Name: tag_mood_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.tag_mood_rules (
    tag character varying(100) NOT NULL,
    mood_id integer NOT NULL,
    weight smallint NOT NULL,
    CONSTRAINT ck_tag_mood_rules_weight CHECK (((weight >= 1) AND (weight <= 3)))
);

--
-- Name: COLUMN tag_mood_rules.tag; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.tag_mood_rules.tag IS 'Discogs style or genre name, exact case';

--
-- Name: COLUMN tag_mood_rules.weight; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.tag_mood_rules.weight IS '1 = hint, 2 = typical, 3 = defining';

--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id integer NOT NULL,
    username character varying(50) NOT NULL,
    email character varying(255) NOT NULL,
    password character varying(1024) NOT NULL,
    is_accepted_terms boolean NOT NULL,
    is_active boolean NOT NULL,
    is_superuser boolean NOT NULL,
    last_login timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    timezone character varying(100) DEFAULT 'Europe/Paris'::character varying NOT NULL,
    role_id integer NOT NULL,
    user_uuid uuid NOT NULL,
    number_of_connections integer NOT NULL,
    token_version integer DEFAULT 0 NOT NULL,
    is_email_confirmed boolean DEFAULT false NOT NULL,
    last_seen_at timestamp with time zone,
    preferred_currency character varying(3) DEFAULT 'EUR'::character varying NOT NULL,
    language character varying(2),
    CONSTRAINT ck_users_language CHECK (((language)::text = ANY ((ARRAY['en'::character varying, 'fr'::character varying, 'es'::character varying, 'pt'::character varying, 'de'::character varying, 'it'::character varying])::text[]))),
    CONSTRAINT ck_users_preferred_currency CHECK (((preferred_currency)::text = ANY ((ARRAY['EUR'::character varying, 'USD'::character varying])::text[])))
);

--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.users_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;

--
-- Name: value_refreshes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.value_refreshes (
    id integer NOT NULL,
    user_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: value_refreshes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.value_refreshes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: value_refreshes_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.value_refreshes_id_seq OWNED BY public.value_refreshes.id;

--
-- Name: vinyl_states; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vinyl_states (
    id integer NOT NULL,
    name character varying(50) NOT NULL,
    description character varying(255)
);

--
-- Name: vinyl_states_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vinyl_states_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: vinyl_states_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vinyl_states_id_seq OWNED BY public.vinyl_states.id;

--
-- Name: wishlist; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.wishlist (
    id integer NOT NULL,
    user_id integer NOT NULL,
    external_id character varying(255) NOT NULL,
    entity_type_id integer NOT NULL,
    external_source_id integer NOT NULL,
    title character varying(512),
    image_url character varying(1024),
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

--
-- Name: wishlist_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.wishlist_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: wishlist_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.wishlist_id_seq OWNED BY public.wishlist.id;

--
-- Name: albums id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.albums ALTER COLUMN id SET DEFAULT nextval('public.albums_id_seq'::regclass);

--
-- Name: artists id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.artists ALTER COLUMN id SET DEFAULT nextval('public.artists_id_seq'::regclass);

--
-- Name: collection_album_copies id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album_copies ALTER COLUMN id SET DEFAULT nextval('public.collection_album_copies_id_seq'::regclass);

--
-- Name: collection_reports id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reports ALTER COLUMN id SET DEFAULT nextval('public.collection_reports_id_seq'::regclass);

--
-- Name: collections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections ALTER COLUMN id SET DEFAULT nextval('public.collections_id_seq'::regclass);

--
-- Name: discogs_imports id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_imports ALTER COLUMN id SET DEFAULT nextval('public.discogs_imports_id_seq'::regclass);

--
-- Name: entity_types id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.entity_types ALTER COLUMN id SET DEFAULT nextval('public.entity_types_id_seq'::regclass);

--
-- Name: external_sources id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_sources ALTER COLUMN id SET DEFAULT nextval('public.external_sources_id_seq'::regclass);

--
-- Name: likes id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes ALTER COLUMN id SET DEFAULT nextval('public.likes_id_seq'::regclass);

--
-- Name: moderation_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_requests ALTER COLUMN id SET DEFAULT nextval('public.moderation_requests_id_seq'::regclass);

--
-- Name: moderation_statuses id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_statuses ALTER COLUMN id SET DEFAULT nextval('public.moderation_statuses_id_seq'::regclass);

--
-- Name: moods id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moods ALTER COLUMN id SET DEFAULT nextval('public.moods_id_seq'::regclass);

--
-- Name: place_likes id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_likes ALTER COLUMN id SET DEFAULT nextval('public.place_likes_id_seq'::regclass);

--
-- Name: place_reports id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_reports ALTER COLUMN id SET DEFAULT nextval('public.place_reports_id_seq'::regclass);

--
-- Name: place_types id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_types ALTER COLUMN id SET DEFAULT nextval('public.place_types_id_seq'::regclass);

--
-- Name: places id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.places ALTER COLUMN id SET DEFAULT nextval('public.places_id_seq'::regclass);

--
-- Name: roles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles ALTER COLUMN id SET DEFAULT nextval('public.roles_id_seq'::regclass);

--
-- Name: users id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);

--
-- Name: value_refreshes id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.value_refreshes ALTER COLUMN id SET DEFAULT nextval('public.value_refreshes_id_seq'::regclass);

--
-- Name: vinyl_states id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vinyl_states ALTER COLUMN id SET DEFAULT nextval('public.vinyl_states_id_seq'::regclass);

--
-- Name: wishlist id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist ALTER COLUMN id SET DEFAULT nextval('public.wishlist_id_seq'::regclass);

--
-- Name: album_moods album_moods_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_moods
    ADD CONSTRAINT album_moods_pkey PRIMARY KEY (album_id, mood_id);

--
-- Name: album_price_requests album_price_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_price_requests
    ADD CONSTRAINT album_price_requests_pkey PRIMARY KEY (album_id);

--
-- Name: album_prices album_prices_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_prices
    ADD CONSTRAINT album_prices_pkey PRIMARY KEY (album_id);

--
-- Name: albums albums_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.albums
    ADD CONSTRAINT albums_pkey PRIMARY KEY (id);

--
-- Name: artists artists_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.artists
    ADD CONSTRAINT artists_pkey PRIMARY KEY (id);

--
-- Name: collection_album_copies collection_album_copies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album_copies
    ADD CONSTRAINT collection_album_copies_pkey PRIMARY KEY (id);

--
-- Name: collection_artist collection_artist_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_artist
    ADD CONSTRAINT collection_artist_pkey PRIMARY KEY (collection_id, artist_id);

--
-- Name: collection_reports collection_reports_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reports
    ADD CONSTRAINT collection_reports_pkey PRIMARY KEY (id);

--
-- Name: collections collections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT collections_pkey PRIMARY KEY (id);

--
-- Name: discogs_api_usage discogs_api_usage_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_api_usage
    ADD CONSTRAINT discogs_api_usage_pkey PRIMARY KEY (hour, source);

--
-- Name: discogs_connections discogs_connections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_connections
    ADD CONSTRAINT discogs_connections_pkey PRIMARY KEY (user_id);

--
-- Name: discogs_imports discogs_imports_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_imports
    ADD CONSTRAINT discogs_imports_pkey PRIMARY KEY (id);

--
-- Name: discogs_oauth_requests discogs_oauth_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_oauth_requests
    ADD CONSTRAINT discogs_oauth_requests_pkey PRIMARY KEY (request_token);

--
-- Name: entity_types entity_types_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.entity_types
    ADD CONSTRAINT entity_types_name_key UNIQUE (name);

--
-- Name: entity_types entity_types_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.entity_types
    ADD CONSTRAINT entity_types_pkey PRIMARY KEY (id);

--
-- Name: exchange_rates exchange_rates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.exchange_rates
    ADD CONSTRAINT exchange_rates_pkey PRIMARY KEY (currency);

--
-- Name: external_sources external_sources_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_sources
    ADD CONSTRAINT external_sources_name_key UNIQUE (name);

--
-- Name: external_sources external_sources_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_sources
    ADD CONSTRAINT external_sources_pkey PRIMARY KEY (id);

--
-- Name: likes likes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT likes_pkey PRIMARY KEY (id);

--
-- Name: moderation_requests moderation_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_requests
    ADD CONSTRAINT moderation_requests_pkey PRIMARY KEY (id);

--
-- Name: moderation_statuses moderation_statuses_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_statuses
    ADD CONSTRAINT moderation_statuses_name_key UNIQUE (name);

--
-- Name: moderation_statuses moderation_statuses_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_statuses
    ADD CONSTRAINT moderation_statuses_pkey PRIMARY KEY (id);

--
-- Name: moods moods_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moods
    ADD CONSTRAINT moods_name_key UNIQUE (name);

--
-- Name: moods moods_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moods
    ADD CONSTRAINT moods_pkey PRIMARY KEY (id);

--
-- Name: place_likes place_likes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_likes
    ADD CONSTRAINT place_likes_pkey PRIMARY KEY (id);

--
-- Name: place_reports place_reports_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_reports
    ADD CONSTRAINT place_reports_pkey PRIMARY KEY (id);

--
-- Name: place_types place_types_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_types
    ADD CONSTRAINT place_types_name_key UNIQUE (name);

--
-- Name: place_types place_types_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_types
    ADD CONSTRAINT place_types_pkey PRIMARY KEY (id);

--
-- Name: places places_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.places
    ADD CONSTRAINT places_pkey PRIMARY KEY (id);

--
-- Name: refresh_sessions refresh_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_sessions
    ADD CONSTRAINT refresh_sessions_pkey PRIMARY KEY (id);

--
-- Name: roles roles_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_name_key UNIQUE (name);

--
-- Name: roles roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_pkey PRIMARY KEY (id);

--
-- Name: tag_mood_rules tag_mood_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tag_mood_rules
    ADD CONSTRAINT tag_mood_rules_pkey PRIMARY KEY (tag, mood_id);

--
-- Name: collection_album uq_collection_album; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album
    ADD CONSTRAINT uq_collection_album PRIMARY KEY (collection_id, album_id);

--
-- Name: albums uq_external_album_id_source; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.albums
    ADD CONSTRAINT uq_external_album_id_source UNIQUE (external_album_id, external_source_id);

--
-- Name: artists uq_external_artist_id_source; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.artists
    ADD CONSTRAINT uq_external_artist_id_source UNIQUE (external_artist_id, external_source_id);

--
-- Name: likes uq_user_collection_like; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT uq_user_collection_like UNIQUE (user_id, collection_id);

--
-- Name: collections uq_user_collection_name; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT uq_user_collection_name UNIQUE (owner_id, name);

--
-- Name: place_likes uq_user_place_like; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_likes
    ADD CONSTRAINT uq_user_place_like UNIQUE (user_id, place_id);

--
-- Name: wishlist uq_wishlist_user_entity_source; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist
    ADD CONSTRAINT uq_wishlist_user_entity_source UNIQUE (user_id, external_id, entity_type_id, external_source_id);

--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

--
-- Name: users users_user_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_user_uuid_key UNIQUE (user_uuid);

--
-- Name: value_refreshes value_refreshes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.value_refreshes
    ADD CONSTRAINT value_refreshes_pkey PRIMARY KEY (id);

--
-- Name: vinyl_states vinyl_states_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vinyl_states
    ADD CONSTRAINT vinyl_states_pkey PRIMARY KEY (id);

--
-- Name: wishlist wishlist_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist
    ADD CONSTRAINT wishlist_pkey PRIMARY KEY (id);

--
-- Name: ix_album_moods_mood_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_album_moods_mood_id ON public.album_moods USING btree (mood_id);

--
-- Name: ix_albums_external_master_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_albums_external_master_id ON public.albums USING btree (external_master_id);

--
-- Name: ix_albums_genres; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_albums_genres ON public.albums USING gin (genres);

--
-- Name: ix_albums_styles; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_albums_styles ON public.albums USING gin (styles);

--
-- Name: ix_albums_title_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_albums_title_trgm ON public.albums USING gin (title public.gin_trgm_ops);

--
-- Name: ix_artists_title_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_artists_title_trgm ON public.artists USING gin (title public.gin_trgm_ops);

--
-- Name: ix_collection_album_album_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collection_album_album_id ON public.collection_album USING btree (album_id);

--
-- Name: ix_collection_album_copies_collection_album; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collection_album_copies_collection_album ON public.collection_album_copies USING btree (collection_id, album_id);

--
-- Name: ix_collection_album_updated_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collection_album_updated_at ON public.collection_album USING btree (updated_at) WHERE (updated_at IS NOT NULL);

--
-- Name: ix_collection_artist_artist_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collection_artist_artist_id ON public.collection_artist USING btree (artist_id);

--
-- Name: ix_collection_artist_updated_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collection_artist_updated_at ON public.collection_artist USING btree (updated_at) WHERE (updated_at IS NOT NULL);

--
-- Name: ix_collections_is_public_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collections_is_public_created_at ON public.collections USING btree (is_public, created_at DESC);

--
-- Name: ix_collections_is_public_updated_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collections_is_public_updated_at ON public.collections USING btree (is_public, updated_at DESC);

--
-- Name: ix_collections_mood_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_collections_mood_id ON public.collections USING btree (mood_id);

--
-- Name: ix_collections_saved_from_collection_id; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_collections_saved_from_collection_id ON public.collections USING btree (saved_from_collection_id);

--
-- Name: ix_collections_share_token; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_collections_share_token ON public.collections USING btree (share_token);

--
-- Name: ix_discogs_imports_user_id_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_discogs_imports_user_id_id ON public.discogs_imports USING btree (user_id, id);

--
-- Name: ix_likes_collection_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_likes_collection_id ON public.likes USING btree (collection_id);

--
-- Name: ix_likes_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_likes_user_id ON public.likes USING btree (user_id);

--
-- Name: ix_moderation_requests_place_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_moderation_requests_place_id ON public.moderation_requests USING btree (place_id);

--
-- Name: ix_moderation_requests_status_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_moderation_requests_status_id ON public.moderation_requests USING btree (status_id);

--
-- Name: ix_moderation_requests_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_moderation_requests_user_id ON public.moderation_requests USING btree (user_id);

--
-- Name: ix_place_likes_place_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_place_likes_place_id ON public.place_likes USING btree (place_id);

--
-- Name: ix_place_likes_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_place_likes_user_id ON public.place_likes USING btree (user_id);

--
-- Name: ix_places_city; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_city ON public.places USING btree (city);

--
-- Name: ix_places_coordinates_exact_search; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_coordinates_exact_search ON public.places USING btree (latitude, longitude) WHERE ((is_valid = true) AND (is_moderated = true) AND (latitude IS NOT NULL) AND (longitude IS NOT NULL));

--
-- Name: ix_places_country; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_country ON public.places USING btree (country);

--
-- Name: ix_places_map_valid_moderated_coords; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_map_valid_moderated_coords ON public.places USING btree (latitude, longitude, id, city) WHERE ((is_valid = true) AND (is_moderated = true) AND (latitude IS NOT NULL) AND (longitude IS NOT NULL));

--
-- Name: ix_places_name; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_name ON public.places USING btree (name);

--
-- Name: ix_places_submitted_by_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_places_submitted_by_id ON public.places USING btree (submitted_by_id);

--
-- Name: ix_refresh_sessions_expires_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_refresh_sessions_expires_at ON public.refresh_sessions USING btree (expires_at);

--
-- Name: ix_refresh_sessions_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_refresh_sessions_user_id ON public.refresh_sessions USING btree (user_id);

--
-- Name: ix_tag_mood_rules_mood_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_tag_mood_rules_mood_id ON public.tag_mood_rules USING btree (mood_id);

--
-- Name: ix_users_email; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_users_email ON public.users USING btree (email);

--
-- Name: ix_users_email_lower; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_users_email_lower ON public.users USING btree (lower((email)::text));

--
-- Name: ix_users_username; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_users_username ON public.users USING btree (username);

--
-- Name: ix_value_refreshes_user_id_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_value_refreshes_user_id_created_at ON public.value_refreshes USING btree (user_id, created_at);

--
-- Name: ix_vinyl_states_name; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ix_vinyl_states_name ON public.vinyl_states USING btree (name);

--
-- Name: ix_wishlist_user_id_entity_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ix_wishlist_user_id_entity_type ON public.wishlist USING btree (user_id, entity_type_id);

--
-- Name: uq_collection_reports_open_per_user; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_collection_reports_open_per_user ON public.collection_reports USING btree (collection_id, user_id) WHERE ((status)::text = 'open'::text);

--
-- Name: uq_place_reports_open_per_user; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_place_reports_open_per_user ON public.place_reports USING btree (place_id, user_id) WHERE ((status)::text = 'open'::text);

--
-- Name: album_moods album_moods_album_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_moods
    ADD CONSTRAINT album_moods_album_id_fkey FOREIGN KEY (album_id) REFERENCES public.albums(id) ON DELETE CASCADE;

--
-- Name: album_moods album_moods_mood_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_moods
    ADD CONSTRAINT album_moods_mood_id_fkey FOREIGN KEY (mood_id) REFERENCES public.moods(id) ON DELETE RESTRICT;

--
-- Name: album_price_requests album_price_requests_album_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_price_requests
    ADD CONSTRAINT album_price_requests_album_id_fkey FOREIGN KEY (album_id) REFERENCES public.albums(id) ON DELETE CASCADE;

--
-- Name: album_prices album_prices_album_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_prices
    ADD CONSTRAINT album_prices_album_id_fkey FOREIGN KEY (album_id) REFERENCES public.albums(id) ON DELETE CASCADE;

--
-- Name: albums albums_external_source_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.albums
    ADD CONSTRAINT albums_external_source_id_fkey FOREIGN KEY (external_source_id) REFERENCES public.external_sources(id);

--
-- Name: artists artists_external_source_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.artists
    ADD CONSTRAINT artists_external_source_id_fkey FOREIGN KEY (external_source_id) REFERENCES public.external_sources(id);

--
-- Name: collection_album collection_album_album_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album
    ADD CONSTRAINT collection_album_album_id_fkey FOREIGN KEY (album_id) REFERENCES public.albums(id) ON DELETE CASCADE;

--
-- Name: collection_album collection_album_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album
    ADD CONSTRAINT collection_album_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.collections(id) ON DELETE CASCADE;

--
-- Name: collection_album_copies collection_album_copies_collection_id_album_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album_copies
    ADD CONSTRAINT collection_album_copies_collection_id_album_id_fkey FOREIGN KEY (collection_id, album_id) REFERENCES public.collection_album(collection_id, album_id) ON DELETE CASCADE;

--
-- Name: collection_album_copies collection_album_copies_state_cover_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album_copies
    ADD CONSTRAINT collection_album_copies_state_cover_fkey FOREIGN KEY (state_cover) REFERENCES public.vinyl_states(id);

--
-- Name: collection_album_copies collection_album_copies_state_record_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_album_copies
    ADD CONSTRAINT collection_album_copies_state_record_fkey FOREIGN KEY (state_record) REFERENCES public.vinyl_states(id);

--
-- Name: collection_artist collection_artist_artist_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_artist
    ADD CONSTRAINT collection_artist_artist_id_fkey FOREIGN KEY (artist_id) REFERENCES public.artists(id) ON DELETE CASCADE;

--
-- Name: collection_artist collection_artist_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_artist
    ADD CONSTRAINT collection_artist_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.collections(id) ON DELETE CASCADE;

--
-- Name: collection_reports collection_reports_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reports
    ADD CONSTRAINT collection_reports_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.collections(id) ON DELETE CASCADE;

--
-- Name: collection_reports collection_reports_resolved_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reports
    ADD CONSTRAINT collection_reports_resolved_by_id_fkey FOREIGN KEY (resolved_by_id) REFERENCES public.users(id) ON DELETE SET NULL;

--
-- Name: collection_reports collection_reports_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reports
    ADD CONSTRAINT collection_reports_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;

--
-- Name: collections collections_mood_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT collections_mood_id_fkey FOREIGN KEY (mood_id) REFERENCES public.moods(id);

--
-- Name: collections collections_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT collections_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: discogs_connections discogs_connections_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_connections
    ADD CONSTRAINT discogs_connections_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: discogs_imports discogs_imports_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_imports
    ADD CONSTRAINT discogs_imports_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.collections(id) ON DELETE SET NULL;

--
-- Name: discogs_imports discogs_imports_saved_copy_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_imports
    ADD CONSTRAINT discogs_imports_saved_copy_collection_id_fkey FOREIGN KEY (saved_copy_collection_id) REFERENCES public.collections(id) ON DELETE SET NULL;

--
-- Name: discogs_imports discogs_imports_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_imports
    ADD CONSTRAINT discogs_imports_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: discogs_oauth_requests discogs_oauth_requests_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discogs_oauth_requests
    ADD CONSTRAINT discogs_oauth_requests_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: collections fk_collections_saved_from_collection_id; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT fk_collections_saved_from_collection_id FOREIGN KEY (saved_from_collection_id) REFERENCES public.collections(id) ON DELETE SET NULL;

--
-- Name: likes likes_collection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT likes_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.collections(id) ON DELETE CASCADE;

--
-- Name: likes likes_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT likes_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: moderation_requests moderation_requests_place_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_requests
    ADD CONSTRAINT moderation_requests_place_id_fkey FOREIGN KEY (place_id) REFERENCES public.places(id) ON DELETE CASCADE;

--
-- Name: moderation_requests moderation_requests_status_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_requests
    ADD CONSTRAINT moderation_requests_status_id_fkey FOREIGN KEY (status_id) REFERENCES public.moderation_statuses(id) ON DELETE CASCADE;

--
-- Name: moderation_requests moderation_requests_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.moderation_requests
    ADD CONSTRAINT moderation_requests_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: place_likes place_likes_place_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_likes
    ADD CONSTRAINT place_likes_place_id_fkey FOREIGN KEY (place_id) REFERENCES public.places(id) ON DELETE CASCADE;

--
-- Name: place_likes place_likes_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_likes
    ADD CONSTRAINT place_likes_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: place_reports place_reports_place_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_reports
    ADD CONSTRAINT place_reports_place_id_fkey FOREIGN KEY (place_id) REFERENCES public.places(id) ON DELETE CASCADE;

--
-- Name: place_reports place_reports_resolved_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_reports
    ADD CONSTRAINT place_reports_resolved_by_id_fkey FOREIGN KEY (resolved_by_id) REFERENCES public.users(id) ON DELETE SET NULL;

--
-- Name: place_reports place_reports_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.place_reports
    ADD CONSTRAINT place_reports_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;

--
-- Name: places places_place_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.places
    ADD CONSTRAINT places_place_type_id_fkey FOREIGN KEY (place_type_id) REFERENCES public.place_types(id);

--
-- Name: places places_submitted_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.places
    ADD CONSTRAINT places_submitted_by_id_fkey FOREIGN KEY (submitted_by_id) REFERENCES public.users(id) ON DELETE SET NULL;

--
-- Name: refresh_sessions refresh_sessions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_sessions
    ADD CONSTRAINT refresh_sessions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: tag_mood_rules tag_mood_rules_mood_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tag_mood_rules
    ADD CONSTRAINT tag_mood_rules_mood_id_fkey FOREIGN KEY (mood_id) REFERENCES public.moods(id) ON DELETE RESTRICT;

--
-- Name: users users_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.roles(id);

--
-- Name: value_refreshes value_refreshes_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.value_refreshes
    ADD CONSTRAINT value_refreshes_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: wishlist wishlist_entity_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist
    ADD CONSTRAINT wishlist_entity_type_id_fkey FOREIGN KEY (entity_type_id) REFERENCES public.entity_types(id) ON DELETE CASCADE;

--
-- Name: wishlist wishlist_external_source_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist
    ADD CONSTRAINT wishlist_external_source_id_fkey FOREIGN KEY (external_source_id) REFERENCES public.external_sources(id) ON DELETE CASCADE;

--
-- Name: wishlist wishlist_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wishlist
    ADD CONSTRAINT wishlist_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Data for Name: moods; Type: TABLE DATA; Schema: public; Owner: -
--

INSERT INTO public.moods (id, name, description) VALUES (1, 'groovy', 'Rhythm-first and danceable. A tight, infectious groove that makes you nod or dance, as in funk, soul, disco or afrobeat.');
INSERT INTO public.moods (id, name, description) VALUES (2, 'aggressive', 'Raw, harsh and intense. Anger, distortion and brute force, as in punk, thrash or hardcore.');
INSERT INTO public.moods (id, name, description) VALUES (3, 'rebellious', 'Defiant, militant or socially conscious. Music of protest, resistance and empowerment, as in roots reggae, punk, conscious hip-hop or protest folk.');
INSERT INTO public.moods (id, name, description) VALUES (4, 'dark', 'Somber, cold or ominous. Bleak atmospheres and a sense of unease, as in post-punk, goth, doom or dark ambient.');
INSERT INTO public.moods (id, name, description) VALUES (5, 'dreamy', 'Hazy, floating and ethereal. Washed-out textures and a weightless, otherworldly feel, as in shoegaze, dream pop or ambient.');
INSERT INTO public.moods (id, name, description) VALUES (6, 'laid_back', 'Relaxed and easygoing with a gentle, swaying groove. Warm and unhurried, as in roots reggae, dub, lounge or yacht rock. Looser and more rhythmic than calm.');
INSERT INTO public.moods (id, name, description) VALUES (7, 'spiritual', 'Devotional, sacred or transcendent. Music of faith, meditation or inner elevation, as in gospel or spiritual jazz.');

--
-- Name: moods_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.moods_id_seq', 7, true);

