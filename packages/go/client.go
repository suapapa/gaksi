// Package gaksi is a Go client for the local Gaksi gRPC API.
package gaksi

import (
	"context"
	"fmt"

	"google.golang.org/grpc"
	"google.golang.org/grpc/credentials/insecure"
	"google.golang.org/grpc/metadata"

	gaksiv1 "github.com/suapapa/gaksi/packages/go/gaksiv1"
)

// DefaultAddr is the default gRPC bind address.
const DefaultAddr = "127.0.0.1:7781"

// Client talks to a running Gaksi gRPC server.
type Client struct {
	conn  *grpc.ClientConn
	rpc   gaksiv1.GaksiClient
	token string
}

// Option configures Dial.
type Option func(*dialConfig)

type dialConfig struct {
	token string
	opts  []grpc.DialOption
}

// WithToken sends Authorization bearer metadata on every call.
func WithToken(token string) Option {
	return func(cfg *dialConfig) {
		cfg.token = token
	}
}

// WithDialOptions appends extra gRPC dial options.
func WithDialOptions(opts ...grpc.DialOption) Option {
	return func(cfg *dialConfig) {
		cfg.opts = append(cfg.opts, opts...)
	}
}

// Dial connects to a Gaksi gRPC server. An empty address uses DefaultAddr.
func Dial(ctx context.Context, addr string, options ...Option) (*Client, error) {
	if addr == "" {
		addr = DefaultAddr
	}
	cfg := dialConfig{}
	for _, option := range options {
		option(&cfg)
	}
	dialOpts := []grpc.DialOption{grpc.WithTransportCredentials(insecure.NewCredentials())}
	dialOpts = append(dialOpts, cfg.opts...)
	conn, err := grpc.NewClient(addr, dialOpts...)
	if err != nil {
		return nil, fmt.Errorf("dial gaksi gRPC %s: %w", addr, err)
	}
	_ = ctx
	return &Client{
		conn:  conn,
		rpc:   gaksiv1.NewGaksiClient(conn),
		token: cfg.token,
	}, nil
}

// Close releases the client connection.
func (c *Client) Close() error {
	if c == nil || c.conn == nil {
		return nil
	}
	return c.conn.Close()
}

// RPC returns the generated gRPC client for calls not wrapped below.
func (c *Client) RPC() gaksiv1.GaksiClient {
	return c.rpc
}

func (c *Client) outgoing(ctx context.Context) context.Context {
	if c.token == "" {
		return ctx
	}
	return metadata.AppendToOutgoingContext(ctx, "authorization", "Bearer "+c.token)
}

// Health reports server status. It does not require a bearer token.
func (c *Client) Health(ctx context.Context) (*gaksiv1.HealthResponse, error) {
	return c.rpc.Health(c.outgoing(ctx), &gaksiv1.HealthRequest{})
}

// State returns the live rig snapshot.
func (c *Client) State(ctx context.Context) (*gaksiv1.State, error) {
	return c.rpc.GetState(c.outgoing(ctx), &gaksiv1.GetStateRequest{})
}

// Model returns static character metadata.
func (c *Client) Model(ctx context.Context) (*gaksiv1.Model, error) {
	return c.rpc.GetModel(c.outgoing(ctx), &gaksiv1.GetModelRequest{})
}

// Characters lists discovered characters and the active slug.
func (c *Client) Characters(ctx context.Context) (*gaksiv1.ListCharactersResponse, error) {
	return c.rpc.ListCharacters(c.outgoing(ctx), &gaksiv1.ListCharactersRequest{})
}

// SwitchCharacter loads another character by slug or path.
func (c *Client) SwitchCharacter(ctx context.Context, character string) (*gaksiv1.SwitchCharacterResponse, error) {
	return c.rpc.SwitchCharacter(c.outgoing(ctx), &gaksiv1.SwitchCharacterRequest{Character: character})
}

// SetExpression sets a base expression, or a temporary reaction when durationMs is non-nil.
func (c *Client) SetExpression(ctx context.Context, name string, durationMs *uint64) (*gaksiv1.SetExpressionResponse, error) {
	return c.rpc.SetExpression(c.outgoing(ctx), &gaksiv1.SetExpressionRequest{
		Name:       name,
		DurationMs: durationMs,
	})
}

// PlayMotion triggers nod, tilt, breeze, hop, or talk.
func (c *Client) PlayMotion(ctx context.Context, name string) (*gaksiv1.PlayMotionResponse, error) {
	return c.rpc.PlayMotion(c.outgoing(ctx), &gaksiv1.PlayMotionRequest{Name: name})
}

// PatchParams sets or unpins parameters. A nil map value unpins that parameter.
func (c *Client) PatchParams(ctx context.Context, params map[string]*float64, pin *bool, mode *string) (*gaksiv1.PatchParamsResponse, error) {
	updates := make([]*gaksiv1.ParamUpdate, 0, len(params))
	for name, value := range params {
		updates = append(updates, &gaksiv1.ParamUpdate{Name: name, Value: value})
	}
	return c.rpc.PatchParams(c.outgoing(ctx), &gaksiv1.PatchParamsRequest{
		Params: updates,
		Pin:    pin,
		Mode:   mode,
	})
}

// ClearPins unpins the named parameters. An empty key list clears every pin.
func (c *Client) ClearPins(ctx context.Context, keys ...string) (*gaksiv1.ClearPinsResponse, error) {
	return c.rpc.ClearPins(c.outgoing(ctx), &gaksiv1.ClearPinsRequest{Keys: keys})
}

// PatchSettings updates breath, physics, hair, and wind strengths.
func (c *Client) PatchSettings(ctx context.Context, req *gaksiv1.PatchSettingsRequest) (*gaksiv1.PatchSettingsResponse, error) {
	if req == nil {
		req = &gaksiv1.PatchSettingsRequest{}
	}
	return c.rpc.PatchSettings(c.outgoing(ctx), req)
}

// PatchToggles updates mode, automatic behaviors, wireframe, layers, background, and global cursor.
func (c *Client) PatchToggles(ctx context.Context, req *gaksiv1.PatchTogglesRequest) (*gaksiv1.PatchTogglesResponse, error) {
	if req == nil {
		req = &gaksiv1.PatchTogglesRequest{}
	}
	return c.rpc.PatchToggles(c.outgoing(ctx), req)
}

// SetPartVisible shows or hides one part layer.
func (c *Client) SetPartVisible(ctx context.Context, id string, visible bool) (*gaksiv1.SetPartVisibleResponse, error) {
	return c.rpc.SetPartVisible(c.outgoing(ctx), &gaksiv1.SetPartVisibleRequest{
		Id:      id,
		Visible: visible,
	})
}

// Talk toggles procedural talking or applies one live lip-sync sample.
func (c *Client) Talk(ctx context.Context, req *gaksiv1.TalkRequest) (*gaksiv1.TalkResponse, error) {
	if req == nil {
		req = &gaksiv1.TalkRequest{}
	}
	return c.rpc.Talk(c.outgoing(ctx), req)
}

// PatchWindow updates overlay, click-through, geometry, zoom, and pan.
func (c *Client) PatchWindow(ctx context.Context, req *gaksiv1.PatchWindowRequest) (*gaksiv1.WindowState, error) {
	if req == nil {
		req = &gaksiv1.PatchWindowRequest{}
	}
	return c.rpc.PatchWindow(c.outgoing(ctx), req)
}

// SetPointer injects a normalized or screen pointer, or clears it.
func (c *Client) SetPointer(ctx context.Context, req *gaksiv1.SetPointerRequest) (*gaksiv1.SetPointerResponse, error) {
	if req == nil {
		req = &gaksiv1.SetPointerRequest{}
	}
	return c.rpc.SetPointer(c.outgoing(ctx), req)
}

// Reset restores the camera view and/or parameters. Nil flags default to true.
func (c *Client) Reset(ctx context.Context, view *bool, params *bool) (*gaksiv1.State, error) {
	return c.rpc.Reset(c.outgoing(ctx), &gaksiv1.ResetRequest{View: view, Params: params})
}

// WatchState streams the live snapshot until the context is cancelled.
func (c *Client) WatchState(ctx context.Context, intervalMs uint32) (grpc.ServerStreamingClient[gaksiv1.State], error) {
	return c.rpc.WatchState(c.outgoing(ctx), &gaksiv1.WatchStateRequest{IntervalMs: intervalMs})
}

// StreamTalk sends live TTS lip-sync frames and returns the last applied state.
func (c *Client) StreamTalk(ctx context.Context, frames []*gaksiv1.TalkFrame) (*gaksiv1.TalkResponse, error) {
	stream, err := c.rpc.StreamTalk(c.outgoing(ctx))
	if err != nil {
		return nil, err
	}
	for _, frame := range frames {
		if err := stream.Send(frame); err != nil {
			return nil, err
		}
	}
	return stream.CloseAndRecv()
}

// Float64 returns a pointer suitable for optional numeric request fields.
func Float64(v float64) *float64 { return &v }

// Bool returns a pointer suitable for optional boolean request fields.
func Bool(v bool) *bool { return &v }

// Uint64 returns a pointer suitable for optional integer request fields.
func Uint64(v uint64) *uint64 { return &v }

// String returns a pointer suitable for optional string request fields.
func String(v string) *string { return &v }

// Uint32 returns a pointer suitable for optional window size fields.
func Uint32(v uint32) *uint32 { return &v }

// Int32 returns a pointer suitable for optional window position fields.
func Int32(v int32) *int32 { return &v }
